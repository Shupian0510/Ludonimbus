//! Reading part of a file in the cloud: to go on with a download that broke
//! off, and to look at a few places of a big file without downloading it.

use super::Unavailable;
use anyhow::{anyhow, Context, Result};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::Duration;

/// Tries in a row that get no byte before a download gives up.
const TRIES: u32 = 3;

/// What [`super::store::Store::open_part`] opened.
pub struct Part {
    pub body: Box<dyn Read + Send>,
    /// Where it starts in the file: 0 from a server that gives whole files only.
    pub from: u64,
    /// How many bytes are to come, when the server says.
    pub len: Option<u64>,
}

impl Part {
    /// The answer to a request for the bytes from `from` on ([`ranged`]).
    pub fn of(resp: ureq::Response, from: u64) -> Part {
        Part {
            from: if resp.status() == 206 { from } else { 0 },
            len: resp.header("Content-Length").and_then(|n| n.parse().ok()),
            body: Box::new(resp.into_reader()),
        }
    }
}

/// `req` for `len` bytes (or all there are) from `from` on, as they are.
pub fn ranged(req: ureq::Request, from: u64, len: Option<u64>) -> ureq::Request {
    let req = req.set("Accept-Encoding", "identity");
    match len {
        Some(n) => req.set("Range", &format!("bytes={from}-{}", from + n.max(1) - 1)),
        None if from > 0 => req.set("Range", &format!("bytes={from}-")),
        None => req,
    }
}

/// The path's file isn't in the cloud.
pub fn not_there(path: &str) -> anyhow::Error {
    let name = path.rsplit('/').next().unwrap_or(path);
    anyhow!(crate::tr!("云端找不到 {name}", "{name} wasn't found in the cloud"))
}

/// What [`super::store::Store::open_part`] gives.
pub type Opened = Option<Result<Option<Part>>>;

/// Download the file that `open` opens from a byte on to `dest`. One that
/// breaks off goes on where it was. `go` hears how many bytes are there, and
/// its error ends it. `false`: the store gives whole files only, nothing was
/// done.
pub fn download(path: &str, dest: &Path, go: &dyn Fn(u64) -> Result<()>, open: &dyn Fn(u64) -> Opened) -> Result<bool> {
    go(0)?;
    let Some(mut opened) = open(0) else { return Ok(false) };
    let mut out = std::fs::File::create(dest).with_context(|| crate::tr!("无法写入 {}", "Can't write {}", dest.display()))?;
    let mut at = 0u64;
    let mut buf = vec![0u8; 256 * 1024];
    let mut tries = 0;
    loop {
        let began = at;
        // What ended it before all was there.
        let broke = match opened {
            Ok(None) => return Err(not_there(path)),
            Err(e) if super::is_unavailable(&e) => Some(e),
            Err(e) => return Err(e),
            Ok(Some(mut part)) => {
                if part.from != at {
                    // From the start again.
                    at = 0;
                    out.set_len(0)?;
                    out.seek(SeekFrom::Start(0))?;
                }
                let end = part.len.map(|n| at + n);
                loop {
                    match part.body.read(&mut buf) {
                        Ok(0) if end.is_some_and(|end| at < end) => break Some(anyhow!(Unavailable("the connection ended early".into()))),
                        Ok(0) => break None,
                        Ok(n) => {
                            out.write_all(&buf[..n]).with_context(|| crate::tr!("无法写入 {}", "Can't write {}", dest.display()))?;
                            at += n as u64;
                            go(at)?;
                        }
                        Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                        Err(e) => break Some(anyhow!(Unavailable(e.to_string()))),
                    }
                }
            }
        };
        let Some(e) = broke else { return Ok(true) };
        tries = if at > began { 0 } else { tries + 1 };
        if tries >= TRIES {
            return Err(e);
        }
        crate::logger::log("cloud", format!("download of {path} broke off after {at} bytes ({e:#}); going on"));
        std::thread::sleep(Duration::from_secs(1));
        go(at)?;
        opened = match open(at) {
            Some(o) => o,
            None => return Err(e),
        };
    }
}

/// The `len` bytes at `from` of the file that `opened` opened there.
/// `None`: this server gives whole files only.
pub fn bytes(opened: Part, from: u64, len: usize) -> Result<Option<Vec<u8>>> {
    if opened.from != from {
        return Ok(None);
    }
    let mut out = Vec::with_capacity(len);
    opened.body.take(len as u64).read_to_end(&mut out).map_err(|e| anyhow!(Unavailable(e.to_string())))?;
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::io::Cursor;

    /// A body that gives `data` and then breaks off.
    struct Cut(Cursor<Vec<u8>>);
    impl Read for Cut {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            match self.0.read(buf)? {
                0 => Err(std::io::Error::other("gone")),
                n => Ok(n),
            }
        }
    }

    #[test]
    fn a_download_goes_on_where_it_broke_off() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path().join("home"));
        let dest = tmp.path().join("x");
        let data: Vec<u8> = (0..200_000u32).map(|i| i as u8).collect();
        let all = data.len() as u64;
        let asked = RefCell::new(Vec::new());
        let run = |whole_only: bool| {
            asked.borrow_mut().clear();
            download("a/x", &dest, &|_| Ok(()), &|from| {
                asked.borrow_mut().push(from);
                let from = if whole_only { 0 } else { from };
                let rest = &data[from as usize..];
                // Twice it ends early: an error, then just an end.
                let body: Box<dyn Read + Send> = match asked.borrow().len() {
                    1 => Box::new(Cut(Cursor::new(rest[..50_000].to_vec()))),
                    2 => Box::new(Cursor::new(rest[..60_000].to_vec())),
                    _ => Box::new(Cursor::new(rest.to_vec())),
                };
                Some(Ok(Some(Part { body, from, len: Some(all - from) })))
            })
        };
        assert!(run(false).unwrap());
        assert_eq!(std::fs::read(&dest).unwrap(), data);
        assert_eq!(*asked.borrow(), [0, 50_000, 110_000]);
        // A server that can't go on starts over.
        assert!(run(true).unwrap());
        assert_eq!(std::fs::read(&dest).unwrap(), data);
        assert_eq!(*asked.borrow(), [0, 50_000, 60_000]);

        assert!(!download("a/x", &dest, &|_| Ok(()), &|_| None).unwrap());
        assert!(download("a/x", &dest, &|_| Ok(()), &|_| Some(Ok(None))).unwrap_err().to_string().contains('x'));
    }

    #[test]
    fn the_bytes_asked_for_or_none() {
        let part = |from| Part { body: Box::new(Cursor::new(b"0123456789".to_vec())), from, len: None };
        assert_eq!(bytes(part(5), 5, 3).unwrap().unwrap(), b"012");
        assert_eq!(bytes(part(0), 5, 3).unwrap(), None);
    }
}
