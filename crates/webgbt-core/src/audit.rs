//! Append-only, hash-chained record of decisions and outcomes. Never holds
//! file contents or command output.

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Value, json};

const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

pub struct Audit {
    path: PathBuf,
    state: Mutex<State>,
}

struct State {
    file: File,
    seq: u64,
    last: String,
}

#[derive(Debug, PartialEq)]
pub struct Verified {
    pub entries: u64,
    /// Operations that started and never finished: their outcome is unknown.
    pub unfinished: Vec<String>,
}

fn link(previous: &str, entry: &Value) -> String {
    crate::sha256_hex(format!("{previous}{entry}").as_bytes())
}

impl Audit {
    /// Open the log, check it, and mark operations a crash left behind.
    pub fn open(path: &Path) -> Result<Self, String> {
        let (seq, last, unfinished) = match read(path) {
            Ok((verified, last)) => (verified.entries, last, verified.unfinished),
            Err(problem) => {
                // Keep the damaged file for inspection and start a new chain.
                let aside = path.with_extension(format!("damaged-{}.jsonl", crate::now_ms()));
                std::fs::rename(path, &aside).map_err(|e| format!("{problem}; and it cannot be set aside: {e}"))?;
                eprintln!("The log was damaged ({problem}). It was kept as {}", aside.display());
                (0, GENESIS.to_string(), Vec::new())
            }
        };
        if let Some(parent) = path.parent() {
            crate::config::create_private_dir(parent).map_err(|e| e.to_string())?;
        }
        let mut options = std::fs::OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(path).map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
        let audit = Self { path: path.to_path_buf(), state: Mutex::new(State { file, seq, last }) };
        for operation in unfinished {
            audit.record("interrupted", &operation, json!({ "outcome": "unknown" }))?;
        }
        Ok(audit)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn record(&self, event: &str, operation: &str, details: Value) -> Result<(), String> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let entry = json!({
            "seq": state.seq + 1,
            "time_ms": crate::now_ms(),
            "event": event,
            "operation": operation,
            "details": details,
        });
        let hash = link(&state.last, &entry);
        let line = format!("{}\n", json!({ "entry": entry, "hash": hash }));
        state.file.write_all(line.as_bytes()).and_then(|()| state.file.flush()).map_err(|e| format!("Cannot write the log: {e}"))?;
        state.seq += 1;
        state.last = hash;
        Ok(())
    }
}

pub fn verify(path: &Path) -> Result<Verified, String> {
    read(path).map(|(verified, _)| verified)
}

fn read(path: &Path) -> Result<(Verified, String), String> {
    let mut verified = Verified { entries: 0, unfinished: Vec::new() };
    let mut last = GENESIS.to_string();
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok((verified, last)),
        Err(error) => return Err(format!("Cannot read {}: {error}", path.display())),
    };
    for (index, line) in BufReader::new(file).lines().enumerate() {
        let number = index + 1;
        let line = line.map_err(|e| format!("line {number}: {e}"))?;
        let record: Value = serde_json::from_str(&line).map_err(|_| format!("line {number} is not valid"))?;
        let entry = &record["entry"];
        let expected = link(&last, entry);
        if record["hash"] != expected || entry["seq"] != json!(number) {
            return Err(format!("line {number} was changed, removed or reordered"));
        }
        let operation = entry["operation"].as_str().unwrap_or_default().to_string();
        match entry["event"].as_str() {
            Some("started") => verified.unfinished.push(operation),
            Some("finished" | "interrupted") => verified.unfinished.retain(|o| *o != operation),
            _ => {}
        }
        last = expected;
        verified.entries += 1;
    }
    Ok((verified, last))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audit.jsonl");
        let audit = Audit::open(&path).unwrap();
        audit.record("started", "a", json!({"tool": "x"})).unwrap();
        audit.record("finished", "a", json!({})).unwrap();
        audit.record("started", "b", json!({})).unwrap();
        (dir, path)
    }

    #[test]
    fn a_clean_log_verifies_and_continues_after_reopening() {
        let (_dir, path) = filled();
        assert_eq!(verify(&path).unwrap(), Verified { entries: 3, unfinished: vec!["b".into()] });
        Audit::open(&path).unwrap().record("started", "c", json!({})).unwrap();
        let verified = verify(&path).unwrap();
        assert_eq!(verified.entries, 5, "the crash of b is recorded, then c");
        assert_eq!(verified.unfinished, ["c"]);
    }

    #[test]
    fn edits_and_removed_lines_are_found() {
        let (_dir, path) = filled();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, text.replace("\"tool\":\"x\"", "\"tool\":\"y\"")).unwrap();
        assert!(verify(&path).unwrap_err().contains("line 1"));
        std::fs::write(&path, text.lines().skip(1).map(|l| format!("{l}\n")).collect::<String>()).unwrap();
        assert!(verify(&path).is_err());
    }

    #[test]
    fn a_damaged_log_is_kept_and_does_not_block_the_start() {
        let (dir, path) = filled();
        std::fs::write(&path, "broken\n").unwrap();
        Audit::open(&path).unwrap().record("started", "z", json!({})).unwrap();
        assert_eq!(verify(&path).unwrap().entries, 1);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
