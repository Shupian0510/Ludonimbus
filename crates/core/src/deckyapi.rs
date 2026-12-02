//! Installing Ludonimbus's Decky plugin through Decky Loader itself, with
//! one click: no terminal, no password. Decky Loader runs as root and
//! serves its frontend in Steam on `127.0.0.1:1337`; its own "Install plugin
//! from ZIP file" (Developer settings) asks that server to install a
//! `file://` ZIP (`utilities/install_plugin`), which answers with a
//! confirmation request (an event), confirmed by `utilities/confirm_plugin_install`:
//! Decky then writes the plugin into its root-owned plugin folder and loads
//! it. Ludonimbus does the same, with the token any program of this device
//! may ask for (`/auth/token`, as the frontend does).
//!
//! Decky Loader 3 serves one WebSocket at a time: connecting drops its
//! frontend's, which reconnects by itself 5 seconds later and so misses the
//! "plugin loaded" event of the install. Once it is back it is asked to load
//! the plugin again ([`reload_in_steam`]); where Steam doesn't run Decky's
//! frontend (desktop mode), the plugin loads with the next Game Mode.

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use serde_json::{json, Value};
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::time::{Duration, Instant};

/// Decky Loader's server.
const HOST: &str = "127.0.0.1:1337";

/// Its messages (Decky Loader 3, `wsrouter.py`).
const CALL: i64 = 0;
const REPLY: i64 = 1;
const ERROR: i64 = -1;
const RECEIVED_RESPONSE: i64 = 3;
const EVENT: i64 = 5;

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(timeout).build()
}

/// The token its frontend authenticates with.
fn token(timeout: Duration) -> Result<String> {
    let t = agent(timeout).get(&format!("http://{HOST}/auth/token")).call()?.into_string()?;
    let t = t.trim();
    if t.is_empty() || t.len() > 128 || !t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        bail!("Decky Loader's token doesn't look like one");
    }
    Ok(t.to_string())
}

/// Decky Loader runs on this device and answers (Linux only).
pub fn available() -> bool {
    cfg!(target_os = "linux") && token(Duration::from_millis(1500)).is_ok()
}

/// Install the plugin in `zip` (its plugin.json's `name`, its `version`)
/// through Decky Loader; done when `homebrew`'s plugin folder has that
/// version.
pub fn install(zip: &Path, name: &str, version: &str, homebrew: &Path) -> Result<()> {
    // Decky reads the file as root, which can't look inside the AppImage's
    // mount (it belongs to this user only): a copy in the cache folder.
    let dir = dirs::cache_dir().context("no cache folder")?.join("ludonimbus");
    std::fs::create_dir_all(&dir).with_context(|| dir.display().to_string())?;
    let copy = dir.join(crate::decky::ZIP_NAME);
    std::fs::copy(zip, &copy).with_context(|| copy.display().to_string())?;
    let token = token(Duration::from_secs(3)).context("Decky Loader doesn't answer")?;
    let mut ws = Ws::connect(&format!("/ws?auth={token}"))?;
    let asked = exchange(&mut ws, &format!("file://{}", copy.display()), name, version);
    ws.close();
    asked?;
    // Decky's steps log their failures rather than reporting them: its
    // plugin folder says whether it worked.
    let until = Instant::now() + Duration::from_secs(20);
    while Instant::now() < until {
        if crate::decky::installed_in(homebrew).as_deref() == Some(version) {
            crate::logger::log("decky", format!("Decky Loader installed {name} {version}"));
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    bail!(crate::tr!("Decky Loader 没有装上插件", "Decky Loader didn't install the plugin"))
}

/// Ask for the install, then confirm it as its prompt would.
fn exchange(ws: &mut Ws, artifact: &str, name: &str, version: &str) -> Result<()> {
    // Far from the ids its frontend counts up from 0, which the server keeps
    // until they are answered.
    let ask = 1_000_000_000 + u64::from(rand::random::<u32>());
    let confirm = ask + 1;
    ws.send(&json!({ "type": CALL, "id": ask, "route": "utilities/install_plugin", "args": [artifact, name, version, "", 0] }))?;
    let deadline = Instant::now() + Duration::from_secs(15);
    let request = loop {
        let m = ws.recv_json(deadline)?.ok_or_else(|| anyhow!("Decky Loader closed the connection"))?;
        settle(ws, &m, &[ask, confirm])?;
        if m["type"].as_i64() == Some(EVENT) && m["event"] == "loader/add_plugin_install_prompt" {
            if let Some(id) = m["args"].get(2).and_then(Value::as_str) {
                break id.to_string();
            }
        }
    };
    ws.send(&json!({ "type": CALL, "id": confirm, "route": "utilities/confirm_plugin_install", "args": [request] }))?;
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        // Its frontend took the connection back: the plugin folder tells.
        let Some(m) = ws.recv_json(deadline)? else { return Ok(()) };
        if settle(ws, &m, &[ask, confirm])? == Some(confirm) {
            return Ok(());
        }
    }
}

/// Acknowledge an answer to one of `ours` (the server keeps it until then),
/// failing on an error; which call it answered.
fn settle(ws: &mut Ws, m: &Value, ours: &[u64]) -> Result<Option<u64>> {
    let Some(id) = m["id"].as_u64().filter(|id| ours.contains(id)) else { return Ok(None) };
    match m["type"].as_i64() {
        Some(REPLY) => {
            ws.send(&json!({ "type": RECEIVED_RESPONSE, "id": id }))?;
            Ok(Some(id))
        }
        Some(ERROR) => {
            let _ = ws.send(&json!({ "type": RECEIVED_RESPONSE, "id": id }));
            let e = &m["error"];
            Err(anyhow!("Decky Loader: {} {}", e["name"].as_str().unwrap_or(""), e["message"].as_str().or(e["error"].as_str()).unwrap_or("")))
        }
        _ => Ok(None),
    }
}

/// Once Decky's frontend is back (it reconnects 5 seconds after Ludonimbus
/// took its connection), ask it to load the plugin `name` it missed. In the
/// background; nothing happens where Steam doesn't run Decky's frontend.
pub fn reload_in_steam(name: &str) {
    let name = name.to_string();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(7));
        let asked = (|| -> Result<Value> {
            let token = token(Duration::from_secs(3))?;
            let code = format!(
                "(async () => {{ if (!window.DeckyBackend) return false; await window.DeckyBackend.call('loader/reload_plugin', {}); return true; }})()",
                serde_json::to_string(&name)?
            );
            let body = json!({ "tab": "SharedJSContext", "run_async": true, "code": code });
            Ok(agent(Duration::from_secs(20))
                .post(&format!("http://{HOST}/methods/execute_in_tab"))
                .set("X-Decky-Auth", &token)
                .send_json(body)?
                .into_json()?)
        })();
        match asked {
            Ok(v) => crate::logger::log("decky", format!("asked Decky's frontend in Steam to load {name}: {v}")),
            Err(e) => crate::logger::log("decky", format!("couldn't ask Decky's frontend in Steam to load {name} (it loads with the next Game Mode): {e:#}")),
        }
    });
}

/// The little of a WebSocket client that talking to Decky Loader needs:
/// text messages, ping and close.
struct Ws {
    stream: TcpStream,
}

fn timed_out(e: &std::io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted)
}

impl Ws {
    fn connect(path: &str) -> Result<Ws> {
        let addr: SocketAddr = HOST.parse()?;
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).context("Decky Loader doesn't answer")?;
        stream.set_read_timeout(Some(Duration::from_millis(500)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        let key = base64::engine::general_purpose::STANDARD.encode(rand::random::<[u8; 16]>());
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: {HOST}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        )?;
        let mut ws = Ws { stream };
        // The answer's head, byte by byte: what follows it are frames.
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            if head.len() > 16 * 1024 {
                bail!("Decky Loader's answer is too long");
            }
            match ws.read(1, deadline)? {
                Some(b) => head.extend(b),
                None => bail!("Decky Loader closed the connection"),
            }
        }
        let text = String::from_utf8_lossy(&head);
        let status = text.lines().next().unwrap_or("");
        if !status.split_whitespace().nth(1).is_some_and(|code| code == "101") {
            bail!("Decky Loader refused the connection: {status}");
        }
        Ok(ws)
    }

    /// `n` bytes, or `None` once the server closed the connection.
    fn read(&mut self, n: usize, deadline: Instant) -> Result<Option<Vec<u8>>> {
        let mut out = vec![0u8; n];
        let mut got = 0;
        while got < n {
            if Instant::now() > deadline {
                bail!("Decky Loader didn't answer in time");
            }
            match self.stream.read(&mut out[got..]) {
                Ok(0) => return Ok(None),
                Ok(k) => got += k,
                Err(e) if timed_out(&e) => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(Some(out))
    }

    /// One frame of ours: masked, as a client's must be.
    fn write_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<()> {
        let mut frame = vec![0x80 | opcode];
        match payload.len() {
            n if n < 126 => frame.push(0x80 | n as u8),
            n if n <= 0xffff => {
                frame.push(0x80 | 126);
                frame.extend_from_slice(&(n as u16).to_be_bytes());
            }
            n => {
                frame.push(0x80 | 127);
                frame.extend_from_slice(&(n as u64).to_be_bytes());
            }
        }
        let mask: [u8; 4] = rand::random();
        frame.extend_from_slice(&mask);
        frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        self.stream.write_all(&frame)?;
        Ok(())
    }

    fn send(&mut self, message: &Value) -> Result<()> {
        self.write_frame(0x1, &serde_json::to_vec(message)?)
    }

    /// The next whole message (pings answered on the way), `None` once the
    /// server closed the connection.
    fn recv(&mut self, deadline: Instant) -> Result<Option<Vec<u8>>> {
        let mut message = Vec::new();
        loop {
            let Some(h) = self.read(2, deadline)? else { return Ok(None) };
            let (fin, opcode, masked) = (h[0] & 0x80 != 0, h[0] & 0x0f, h[1] & 0x80 != 0);
            let len = match h[1] & 0x7f {
                126 => match self.read(2, deadline)? {
                    Some(b) => u64::from(u16::from_be_bytes([b[0], b[1]])),
                    None => return Ok(None),
                },
                127 => match self.read(8, deadline)? {
                    Some(b) => u64::from_be_bytes(b.try_into().map_err(|_| anyhow!("frame length"))?),
                    None => return Ok(None),
                },
                n => u64::from(n),
            };
            if len > 16 * 1024 * 1024 {
                bail!("Decky Loader sent a message too large");
            }
            let mask = if masked { self.read(4, deadline)? } else { Some(Vec::new()) };
            let (Some(mask), Some(mut payload)) = (mask, self.read(len as usize, deadline)?) else { return Ok(None) };
            if masked {
                payload.iter_mut().enumerate().for_each(|(i, b)| *b ^= mask[i % 4]);
            }
            match opcode {
                0x8 => return Ok(None),
                0x9 => self.write_frame(0xA, &payload)?,
                0x0..=0x2 => {
                    message.extend_from_slice(&payload);
                    if fin {
                        return Ok(Some(message));
                    }
                }
                _ => {}
            }
        }
    }

    /// The next message read as JSON (`null` when it isn't).
    fn recv_json(&mut self, deadline: Instant) -> Result<Option<Value>> {
        Ok(self.recv(deadline)?.map(|m| serde_json::from_slice(&m).unwrap_or(Value::Null)))
    }

    fn close(mut self) {
        let _ = self.write_frame(0x8, &1000u16.to_be_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A server frame (unmasked) with `payload`.
    fn frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
        let mut f = vec![0x80 | opcode];
        if payload.len() < 126 {
            f.push(payload.len() as u8);
        } else {
            f.push(126);
            f.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        }
        f.extend_from_slice(payload);
        f
    }

    /// A client frame read off the wire, unmasked: (opcode, payload).
    fn read_client_frame(s: &mut TcpStream) -> (u8, Vec<u8>) {
        let mut h = [0u8; 2];
        s.read_exact(&mut h).unwrap();
        assert_eq!(h[1] & 0x80, 0x80, "a client's frames are masked");
        let mut len = u64::from(h[1] & 0x7f);
        if len == 126 {
            let mut b = [0u8; 2];
            s.read_exact(&mut b).unwrap();
            len = u64::from(u16::from_be_bytes(b));
        }
        let mut mask = [0u8; 4];
        s.read_exact(&mut mask).unwrap();
        let mut p = vec![0u8; len as usize];
        s.read_exact(&mut p).unwrap();
        p.iter_mut().enumerate().for_each(|(i, b)| *b ^= mask[i % 4]);
        (h[0] & 0x0f, p)
    }

    #[test]
    fn talks_to_a_websocket_server_like_deckys() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut head = Vec::new();
            let mut b = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                s.read_exact(&mut b).unwrap();
                head.push(b[0]);
            }
            let head = String::from_utf8(head).unwrap();
            assert!(head.starts_with("GET /ws?auth=abc HTTP/1.1\r\n"), "{head}");
            assert!(head.contains("Upgrade: websocket\r\n") && head.contains("Sec-WebSocket-Key: "));
            s.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n").unwrap();
            // The client's call.
            let (op, call) = read_client_frame(&mut s);
            assert_eq!(op, 1);
            let call: Value = serde_json::from_slice(&call).unwrap();
            assert_eq!(call["route"], "utilities/install_plugin");
            assert_eq!(call["args"][0], "file:///tmp/Ludonimbus-decky.zip");
            // A ping, a message in two pieces, a long one, then close.
            s.write_all(&frame(0x9, b"hi")).unwrap();
            let (op, pong) = read_client_frame(&mut s);
            assert_eq!((op, pong.as_slice()), (0xA, b"hi".as_slice()));
            let event = json!({ "type": EVENT, "event": "loader/add_plugin_install_prompt", "args": ["Ludonimbus", "1.0.1", "1733.5", "", 0] }).to_string();
            let (a, b) = event.as_bytes().split_at(10);
            let mut first = frame(0x1, a);
            first[0] &= 0x7f; // not the last piece
            s.write_all(&first).unwrap();
            s.write_all(&frame(0x0, b)).unwrap();
            let long = json!({ "type": EVENT, "event": "loader/plugin_download_info", "args": ["x".repeat(300)] }).to_string();
            s.write_all(&frame(0x1, long.as_bytes())).unwrap();
            s.write_all(&frame(0x8, &1000u16.to_be_bytes())).unwrap();
        });
        // Connect to the test server instead of Decky's port.
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
        write!(stream, "GET /ws?auth=abc HTTP/1.1\r\nHost: {HOST}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: a2V5a2V5a2V5a2V5a2V5aw==\r\nSec-WebSocket-Version: 13\r\n\r\n").unwrap();
        let mut ws = Ws { stream };
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.extend(ws.read(1, deadline).unwrap().unwrap());
        }
        ws.send(
            &json!({ "type": CALL, "id": 7, "route": "utilities/install_plugin", "args": ["file:///tmp/Ludonimbus-decky.zip", "Ludonimbus", "1.0.1", "", 0] }),
        )
        .unwrap();
        let m = ws.recv_json(deadline).unwrap().unwrap();
        assert_eq!(m["args"][2], "1733.5", "the pieces make one message, the ping was answered");
        let m = ws.recv_json(deadline).unwrap().unwrap();
        assert_eq!(m["args"][0].as_str().unwrap().len(), 300, "a 16-bit length");
        assert!(ws.recv_json(deadline).unwrap().is_none(), "closed");
        server.join().unwrap();
    }

    #[test]
    fn answers_are_acknowledged_and_errors_said() {
        // `settle` only looks at answers to our calls.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let (_, ack) = read_client_frame(&mut s);
            let ack: Value = serde_json::from_slice(&ack).unwrap();
            assert_eq!((ack["type"].as_i64(), ack["id"].as_u64()), (Some(RECEIVED_RESPONSE), Some(5)));
            let (_, ack) = read_client_frame(&mut s);
            assert_eq!(serde_json::from_slice::<Value>(&ack).unwrap()["id"], 6);
        });
        let mut ws = Ws { stream: TcpStream::connect(("127.0.0.1", port)).unwrap() };
        assert_eq!(settle(&mut ws, &json!({ "type": REPLY, "id": 99, "result": null }), &[5, 6]).unwrap(), None, "the frontend's");
        assert_eq!(settle(&mut ws, &json!({ "type": EVENT, "event": "x" }), &[5, 6]).unwrap(), None);
        assert_eq!(settle(&mut ws, &json!({ "type": REPLY, "id": 5, "result": null }), &[5, 6]).unwrap(), Some(5));
        let e = settle(&mut ws, &json!({ "type": ERROR, "id": 6, "error": { "name": "KeyError", "message": "'1733.5'" } }), &[5, 6]).unwrap_err();
        assert!(format!("{e}").contains("KeyError"), "{e}");
        server.join().unwrap();
    }
}
