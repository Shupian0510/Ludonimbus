//! The local API another program here serves, for a program that serves none
//! itself: the big screen, whose plugins poll the background service
//! ([`super::plugin`]), and the command line. Spoken to as the plugins do,
//! with the port and the token of `agent.json`.

use super::{live_owner, read_agent_file};
use anyhow::{bail, Result};
use serde_json::Value;
use std::time::Duration;

pub struct Client {
    port: u16,
    token: String,
}

impl Client {
    /// The API another program serves; `None` without one, and when this
    /// process is the one that does.
    pub fn other() -> Option<Client> {
        let owner = live_owner()?;
        let info = read_agent_file().filter(|i| i.pid == owner)?;
        (info.pid != std::process::id()).then_some(Client { port: info.port, token: info.token })
    }

    pub fn get(&self, path: &str, timeout: Duration) -> Result<Value> {
        self.call("GET", path, timeout)
    }

    pub fn post(&self, path: &str, timeout: Duration) -> Result<Value> {
        self.call("POST", path, timeout)
    }

    /// The answer, or (as the error) what it says went wrong.
    fn call(&self, method: &str, path: &str, timeout: Duration) -> Result<Value> {
        let agent = ureq::AgentBuilder::new().timeout(timeout).build();
        let url = format!("http://127.0.0.1:{}{path}", self.port);
        let answer = agent.request(method, &url).set("Authorization", &format!("Bearer {}", self.token)).call();
        match answer {
            Ok(r) => Ok(r.into_json()?),
            Err(ureq::Error::Status(code, r)) => {
                let body: Value = r.into_json().unwrap_or(Value::Null);
                match body["error"].as_str() {
                    Some(why) => bail!("{why}"),
                    None => bail!("HTTP {code}"),
                }
            }
            Err(e) => Err(e.into()),
        }
    }
}

/// A query value, as the API reads it back.
pub fn escape(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}
