//! Follow the clipboard, for chats that cannot connect: the person copies a
//! request and pastes the result. Everything without this computer's code is
//! ignored and never kept.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use webgbt_core::config::write_private;
use webgbt_core::{Engine, Paths, SubmitOptions, constant_time_eq, random_hex, sha256_hex};
use webgbt_protocol::relay::{self, RelayRequest};
use webgbt_protocol::{Status, ToolCall};

use crate::console::RELAY;

const LOOK: Duration = Duration::from_millis(400);
/// Larger clipboards are never requests.
const MAX_TEXT: usize = 2 * 1024 * 1024;

/// The clipboard, so that tests need no desktop.
pub trait Board {
    fn read(&mut self) -> Option<String>;
    fn write(&mut self, text: &str) -> Result<(), String>;
}

struct System(arboard::Clipboard);

impl Board for System {
    fn read(&mut self) -> Option<String> {
        self.0.get_text().ok()
    }
    fn write(&mut self, text: &str) -> Result<(), String> {
        self.0.set_text(text).map_err(|e| e.to_string())
    }
}

#[derive(Default)]
struct Stage {
    /// `off`, `waiting`, `nocode`, `working`, `ready`, `kept` or `unavailable`.
    name: &'static str,
    /// Rounds so far, so that the page can tell one result from the next.
    round: u32,
    /// A result that waits because something else was copied meanwhile.
    kept: Option<String>,
}

pub struct Clipboard {
    engine: Engine,
    paths: Paths,
    stage: Mutex<Stage>,
}

impl Clipboard {
    pub fn new(engine: Engine, paths: Paths) -> Self {
        Self { engine, paths, stage: Mutex::new(Stage { name: "off", ..Stage::default() }) }
    }

    /// Stays the same, so that a chat still works after a restart.
    pub fn code(&self) -> Result<String, String> {
        let path = self.paths.state().join("clipboard-code");
        if let Ok(code) = std::fs::read_to_string(&path)
            && code.len() == 12
        {
            return Ok(code);
        }
        let code = random_hex(6);
        write_private(&path, code.as_bytes()).map_err(|e| e.to_string())?;
        Ok(code)
    }

    pub fn view(&self) -> Value {
        let stage = self.stage.lock().unwrap_or_else(|e| e.into_inner());
        json!({ "on": self.engine.config().clipboard, "stage": stage.name, "round": stage.round, "kept": stage.kept })
    }

    fn enter(&self, name: &'static str, kept: Option<String>) {
        {
            let mut stage = self.stage.lock().unwrap_or_else(|e| e.into_inner());
            if stage.name == name && stage.kept == kept {
                return;
            }
            if name == "working" {
                stage.round += 1;
            }
            (stage.name, stage.kept) = (name, kept);
        }
        self.engine.touch();
    }

    /// Runs on a thread of its own: some systems tie a clipboard to a thread,
    /// and on Linux its content lives only as long as its owner.
    pub fn follow(self: Arc<Self>, stop: CancellationToken) {
        let handle = tokio::runtime::Handle::current();
        std::thread::spawn(move || {
            let mut board = None;
            let mut seen = String::new();
            while !stop.is_cancelled() {
                std::thread::sleep(LOOK);
                if !self.engine.config().clipboard {
                    board = None;
                    self.enter("off", None);
                    continue;
                }
                if board.is_none() {
                    match arboard::Clipboard::new() {
                        Ok(found) => {
                            board = Some(System(found));
                            self.enter("waiting", None);
                        }
                        Err(_) => {
                            self.enter("unavailable", None);
                            std::thread::sleep(LOOK * 10);
                            continue;
                        }
                    }
                }
                if let Some(board) = &mut board {
                    self.look(board, &mut seen, &handle);
                }
            }
        });
    }

    /// One look. `seen` is a hash of the text that was dealt with last.
    fn look(&self, board: &mut impl Board, seen: &mut String, handle: &tokio::runtime::Handle) {
        let Some(text) = board.read().filter(|text| text.len() <= MAX_TEXT) else { return };
        let hash = sha256_hex(text.as_bytes());
        if hash == *seen {
            return;
        }
        *seen = hash;
        if !text.contains("\"tool\"") || text.starts_with(relay::PRIMER_START) {
            return;
        }
        let Ok(requests) = relay::parse(&text) else { return };
        let code = self.code().unwrap_or_default();
        if !requests.iter().all(|r| r.code.as_deref().is_some_and(|c| constant_time_eq(c, &code))) {
            return self.enter("nocode", None);
        }
        self.enter("working", None);
        let answers = requests.into_iter().map(|request| handle.spawn(answer(self.engine.clone(), request)));
        let answers: Vec<_> = answers.collect();
        let result: Vec<String> = answers.into_iter().filter_map(|answer| handle.block_on(answer).ok()).collect();
        let result = result.join("\n");
        // Only the request itself is replaced, never something copied since.
        let untouched = board.read().is_some_and(|now| now == text);
        if untouched && board.write(&result).is_ok() {
            *seen = sha256_hex(board.read().unwrap_or_default().as_bytes());
            self.enter("ready", None);
        } else {
            self.enter("kept", Some(result));
        }
    }
}

async fn answer(engine: Engine, request: RelayRequest) -> String {
    let options = SubmitOptions { always_ask: true, request_name: Some(request.id.clone()), ..SubmitOptions::default() };
    let mut reply = engine.submit(RELAY, request.call(), options).await;
    // The person who answers the card is the one who waits here.
    while reply.status == Status::AwaitingApproval
        && let Some(id) = &reply.operation_id
    {
        let wait = ToolCall { tool: webgbt_core::engine::WAIT_TOOL.into(), args: json!({ "operation_id": id }) };
        reply = engine.submit(RELAY, wait, SubmitOptions::default()).await;
    }
    relay::render_result(&request.id, &reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use webgbt_core::Config;
    use webgbt_core::audit::Audit;

    #[derive(Default)]
    struct Fake {
        text: String,
        /// Copied by the person while the request runs.
        meanwhile: Option<String>,
        reads: u32,
    }
    impl Board for Fake {
        fn read(&mut self) -> Option<String> {
            self.reads += 1;
            if self.reads == 2
                && let Some(text) = self.meanwhile.take()
            {
                self.text = text;
            }
            Some(self.text.clone())
        }
        fn write(&mut self, text: &str) -> Result<(), String> {
            self.text = text.into();
            Ok(())
        }
    }

    fn lane(dir: &std::path::Path) -> Clipboard {
        let config = Config { full_access: true, clipboard: true, ..Config::default() };
        let engine = Engine::new(webgbt_tools::registry(), config, None, dir.join("state"), Audit::open(&dir.join("log")).unwrap());
        Clipboard::new(engine, Paths::new(dir.into()))
    }

    fn block(code: &str) -> String {
        format!("```webgbt\n{{\"v\":1,\"code\":\"{code}\",\"id\":\"1\",\"tool\":\"list_dir\",\"args\":{{\"path\":\"\"}}}}\n```")
    }

    /// Blocks like the thread that follows the clipboard, so it needs one too.
    async fn look(lane: Clipboard, mut board: Fake) -> (Clipboard, Fake, String) {
        let handle = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let mut seen = String::new();
            lane.look(&mut board, &mut seen, &handle);
            (lane, board, seen)
        })
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn a_request_with_the_code_becomes_its_result() {
        let dir = tempfile::tempdir().unwrap();
        let lane = lane(dir.path());
        let code = lane.code().unwrap();
        assert_eq!(lane.code().unwrap(), code, "the code outlives a restart");
        let (lane, board, seen) = look(lane, Fake { text: block(&code), ..Fake::default() }).await;
        assert!(board.text.starts_with("```webgbt-result") && board.text.contains("Every drive"), "{}", board.text);
        assert_eq!(seen, sha256_hex(board.text.as_bytes()), "its own result is not looked at again");
        assert_eq!(lane.view()["stage"], "ready");
    }

    #[tokio::test]
    async fn anything_else_on_the_clipboard_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let mut lane = lane(dir.path());
        let code = lane.code().unwrap();
        let without = block("x").replace("\"code\":\"x\",", "");
        let primer = relay::primer(&lane.engine.tools(), &[], true, Some(&code));
        assert!(primer.contains(&format!("\"code\":\"{code}\"")));
        for text in [primer, "my password".to_string(), without, block("000000000000"), format!("{}\n{}", block(&code), block("other"))] {
            let (back, board, _) = look(lane, Fake { text: text.clone(), ..Fake::default() }).await;
            assert_eq!(board.text, text);
            assert!(back.engine.operations().is_empty());
            lane = back;
        }
    }

    #[tokio::test]
    async fn what_was_copied_meanwhile_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let lane = lane(dir.path());
        let text = block(&lane.code().unwrap());
        let (lane, board, _) = look(lane, Fake { text, meanwhile: Some("a phone number".into()), reads: 0 }).await;
        assert_eq!(board.text, "a phone number");
        assert_eq!(lane.view()["stage"], "kept");
        assert!(lane.view()["kept"].as_str().unwrap().contains("Every drive"));
    }
}
