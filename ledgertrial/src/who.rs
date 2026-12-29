//! What a lock file says of a program here: whether another one can tell from it that this one is gone. Says only which parts are there, never what is in
//! them: the number of the computer is nobody's business.
use crate::ledger::trial::turn;
use crate::{another, fresh};
use anyhow::{anyhow, Result};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read};
use std::process::Stdio;

fn there(v: &Value) -> &'static str {
    if v.is_null() { "NOT THERE" } else { "there" }
}

pub fn who() -> Result<()> {
    println!("{} {}, {} processors", std::env::consts::OS, std::env::consts::ARCH, std::thread::available_parallelism().map_or(0, |n| n.get()));
    let dir = fresh("who");
    let held = turn(&dir).map_err(|e| anyhow!(e))?;
    let text = std::fs::read(dir.join("sync.lock"))?;
    let v: Value = serde_json::from_slice(&text)?;
    println!("a lock file says: when it started {}, which computer {}, which start of it {}, whose numbers {}, the computer's name {}; it has the lock of the system: {}", there(&v["started"]), there(&v["machine"]), there(&v["boot"]), there(&v["numbers"]), there(&v["computer"]), v["guarded"]);
    drop(held);
    // Ended with its file in place: does the next one see that it is gone? With the lock of the system, and without.
    for (what, guard, apart) in [("with the lock of the system", true, false), ("without it", false, false), ("with it, the other one in a sandbox", true, true), ("without it, the other one in a sandbox", false, true)] {
        if apart && !cfg!(target_os = "linux") {
            continue;
        }
        if apart {
            std::env::set_var("SANDBOX", "1");
        }
        let d = dir.join(format!("{guard}-{apart}"));
        std::fs::create_dir_all(&d)?;
        let mut c = another(apart);
        c.args(["in-left", d.to_str().unwrap(), "100000"]).stdout(Stdio::piped()).stderr(Stdio::piped());
        if !guard {
            c.env("NO_GUARD", "1");
        }
        let mut p = c.spawn()?;
        let mut out = BufReader::new(p.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line)?;
        if line.trim() != "in" {
            let mut e = String::new();
            p.stderr.take().unwrap().read_to_string(&mut e)?;
            println!("    {what}: can't be tried here: {} {}", line.trim(), e.trim().lines().last().unwrap_or_default());
            continue;
        }
        p.kill()?;
        p.wait()?;
        out.read_to_string(&mut line)?;
        let _ = std::fs::remove_file(d.join("inside"));
        let mut c = another(false);
        c.args(["in-left", d.to_str().unwrap(), "0"]).stdout(Stdio::piped());
        if !guard {
            c.env("NO_GUARD", "1");
        }
        println!("    one that was ended, {what}: the next one says {}", String::from_utf8_lossy(&c.output()?.stdout).trim().replace("in\n", ""));
    }
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
