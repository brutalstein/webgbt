//! Full access: nothing asks, every folder is open, and many things run at once.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use webgbt_core::audit::Audit;
use webgbt_core::config::{Limits, Root};
use webgbt_core::{Config, Engine, SubmitOptions};
use webgbt_protocol::{ErrorCode, Reply, Status, ToolCall};

struct Desk {
    engine: Engine,
    /// Not opened by name.
    base: PathBuf,
    home: PathBuf,
    _dir: tempfile::TempDir,
}

fn desk(full_access: bool) -> Desk {
    let dir = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(dir.path()).unwrap();
    let home = base.join("webgbt-home");
    for folder in ["named/src", "elsewhere/deep", "webgbt-home/keys"] {
        std::fs::create_dir_all(base.join(folder)).unwrap();
    }
    std::fs::write(base.join("elsewhere/a.txt"), "one\ntwo\nthree\n").unwrap();
    std::fs::write(base.join("elsewhere/.env"), "PASSWORD=never-show\n").unwrap();
    std::fs::write(home.join("keys/chatgpt"), "the-connection-key").unwrap();
    let folder = Root { name: "named".into(), path: base.join("named"), write: false, commands: false };
    let config =
        Config { full_access, roots: vec![folder], limits: Limits { inline_wait_seconds: 3, ..Limits::default() }, ..Config::default() };
    config.save(&home.join("config.toml")).unwrap();
    let audit = Audit::open(&home.join("audit.jsonl")).unwrap();
    let engine = Engine::new(webgbt_tools::registry(), config, Some(home.join("config.toml")), home.join("state"), audit);
    Desk { engine, base, home, _dir: dir }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

impl Desk {
    fn at(&self, path: &str) -> String {
        text(&self.base.join(path))
    }
    async fn call(&self, tool: &str, args: Value) -> Reply {
        self.engine.submit("chat", ToolCall { tool: tool.into(), args }, SubmitOptions::default()).await
    }
}

fn python() -> &'static str {
    if cfg!(windows) { "python" } else { "python3" }
}

#[tokio::test]
async fn any_folder_is_open_under_its_ordinary_path_and_nothing_asks() {
    let d = desk(true);
    let read = d.call("read_file", json!({ "path": d.at("elsewhere/a.txt") })).await;
    assert_eq!(read.status, Status::Ok, "{}", read.text);
    assert!(read.text.contains("two"), "{}", read.text);

    let list = d.call("list_dir", json!({ "path": d.at("elsewhere") })).await;
    assert!(list.text.contains("deep/") && !list.text.contains(".env"), "{}", list.text);
    let found = d.call("search", json!({ "path": d.at("elsewhere"), "query": "thr" })).await;
    assert!(found.text.contains(&d.at("elsewhere/a.txt")), "{}", found.text);
    let top = d.call("list_dir", json!({ "path": "" })).await;
    assert!(top.text.contains("Every drive") && top.text.contains("named/"), "{}", top.text);

    let new = d.at("elsewhere/new/folder/b.txt");
    let edit = json!({ "edits": [{ "path": new, "old_text": "", "new_text": "made\n" }] });
    assert_eq!(d.call("edit_files", edit).await.status, Status::Ok);
    assert_eq!(std::fs::read_to_string(&new).unwrap(), "made\n");
    let run = d
        .call(
            "run_command",
            json!({ "cwd": d.at("elsewhere"), "program": python(), "args": ["-"], "input": "import os\nprint('in', os.getcwd())" }),
        )
        .await;
    assert!(run.status == Status::Ok && run.text.contains("in ") && run.text.contains("elsewhere"), "{}", run.text);
    assert!(d.engine.operations().iter().all(|o| o.status == Status::Ok));
}

#[tokio::test]
async fn without_full_access_a_full_path_only_leads_into_opened_folders() {
    let d = desk(false);
    let refused = d.call("read_file", json!({ "path": d.at("elsewhere/a.txt") })).await;
    assert_eq!(refused.code, Some(ErrorCode::OutsideRoot));
    std::fs::write(d.base.join("named/src/x.txt"), "inside").unwrap();
    let engine = d.engine.clone();
    let path = d.at("named/src/x.txt");
    let call = tokio::spawn(async move {
        engine.submit("chat", ToolCall { tool: "read_file".into(), args: json!({ "path": path }) }, SubmitOptions::default()).await
    });
    let card = loop {
        if let Some(card) = d.engine.operations().pop() {
            break card;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    };
    assert!(card.summary.contains("named/src/x.txt"), "{}", card.summary);
    d.engine.decide(&card.id, webgbt_core::policy::Decision::Once).unwrap();
    assert!(call.await.unwrap().text.contains("inside"));
}

#[tokio::test]
async fn secrets_and_webgbts_own_folder_stay_closed_to_the_file_tools() {
    let d = desk(true);
    for path in [d.at("elsewhere/.env"), text(&d.home.join("keys/chatgpt")), text(&d.home.join("config.toml"))] {
        let reply = d.call("read_file", json!({ "path": path })).await;
        assert_eq!(reply.code, Some(ErrorCode::SensitivePath), "{path}: {}", reply.text);
    }
    let planted = json!({ "edits": [{ "path": text(&d.home.join("new.toml")), "old_text": "", "new_text": "x" }] });
    assert_eq!(d.call("edit_files", planted).await.code, Some(ErrorCode::SensitivePath));
    let search =
        d.call("search", json!({ "path": text(&d.base), "query": "the-connection-key|never-show|full_access", "regex": true })).await;
    assert!(search.text.contains("No matches"), "{}", search.text);
}

#[tokio::test]
async fn links_may_lead_anywhere_but_not_to_a_secret() {
    let d = desk(true);
    let link = |target: &Path, at: &Path| {
        #[cfg(unix)]
        return std::os::unix::fs::symlink(target, at).is_ok();
        #[cfg(windows)]
        return std::os::windows::fs::symlink_file(target, at).is_ok();
    };
    // Windows allows links only to some users.
    if !link(&d.base.join("elsewhere/a.txt"), &d.base.join("named/good.txt")) {
        return;
    }
    link(&d.base.join("elsewhere/.env"), &d.base.join("named/harmless.txt"));
    assert!(d.call("read_file", json!({ "path": "named/good.txt" })).await.text.contains("two"));
    assert_eq!(d.call("read_file", json!({ "path": "named/harmless.txt" })).await.code, Some(ErrorCode::SensitivePath));
}

#[tokio::test]
async fn edits_of_one_file_from_one_batch_all_arrive() {
    let d = desk(true);
    let lines: String = (0..12).map(|n| format!("line {n} old\n")).collect();
    std::fs::write(d.base.join("elsewhere/many.txt"), lines).unwrap();
    let calls: Vec<Value> = (0..12)
        .map(|n| json!({ "tool": "edit_files", "args": { "edits": [{ "path": d.at("elsewhere/many.txt"), "old_text": format!("line {n} old"), "new_text": format!("line {n} new") }] } }))
        .collect();
    let reply = d.call("run_many", json!({ "calls": calls })).await;
    assert_eq!(reply.status, Status::Ok, "{}", reply.text);
    let now = std::fs::read_to_string(d.base.join("elsewhere/many.txt")).unwrap();
    assert!(!now.contains("old") && now.lines().count() == 12, "{now}");
}

#[tokio::test]
async fn a_server_keeps_running_while_other_work_goes_on_until_it_is_stopped() {
    let d = desk(true);
    let beat = "import time\nwhile True:\n  print('beat', flush=True)\n  open('beats.txt','a').write('x')\n  time.sleep(0.05)\n";
    let begun = Instant::now();
    let server = json!({ "tool": "run_command", "args": { "cwd": d.at("elsewhere"), "program": python(), "args": ["-u", "-c", beat], "background": true } });
    let look = json!({ "tool": "read_file", "args": { "path": d.at("elsewhere/a.txt") } });
    let both = d.call("run_many", json!({ "calls": [server, look] })).await;
    assert_eq!(both.status, Status::Ok, "a batch does not wait for a server to end: {}", both.text);
    assert!(begun.elapsed() < Duration::from_secs(8));
    assert!(both.text.contains("Runs in the background") && both.text.contains("beat") && both.text.contains("two"), "{}", both.text);

    let id = d.engine.operations().into_iter().find(|o| o.tool == "run_command").unwrap().id;
    let stopped = d.call("stop_operation", json!({ "operation_id": id })).await;
    assert!(stopped.status == Status::Ok && stopped.text.contains("beat"), "{}", stopped.text);
    let beats = || std::fs::metadata(d.base.join("elsewhere/beats.txt")).unwrap().len();
    let after = beats();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(beats(), after, "the program itself has ended");
}

#[tokio::test]
async fn a_background_command_that_fails_at_once_says_so() {
    let d = desk(true);
    let reply = d
        .call(
            "run_command",
            json!({ "cwd": d.at("elsewhere"), "program": python(), "args": ["-c", "print('port in use'); exit(3)"], "background": true }),
        )
        .await;
    assert!(reply.status == Status::Error && reply.text.contains("port in use") && reply.text.contains("exit code 3"), "{}", reply.text);
}

#[tokio::test]
async fn a_plan_can_belong_to_any_folder() {
    let d = desk(true);
    let begin = json!({ "folder": d.at("elsewhere"), "goal": "Tidy", "request": "tidy it up", "add": ["one"] });
    assert_eq!(d.call("update_plan", begin).await.status, Status::Ok);
    assert!(d.call("project_overview", json!({ "path": d.at("elsewhere") })).await.text.contains("tidy it up"));
    assert!(!d.call("project_overview", json!({ "path": d.at("elsewhere/deep") })).await.text.contains("tidy it up"));
    let plans = webgbt_tools::plan::recent(d.engine.state(), 5);
    assert_eq!(plans[0].folder, d.at("elsewhere"));
}

#[tokio::test]
async fn switching_it_off_closes_everything_again() {
    let d = desk(true);
    let mut config = Config::load(&d.home.join("config.toml")).unwrap();
    assert_eq!(config.roots.len(), 1, "drives never reach the settings file");
    config.full_access = false;
    std::thread::sleep(Duration::from_millis(20));
    config.save(&d.home.join("config.toml")).unwrap();
    let reply = d.call("read_file", json!({ "path": d.at("elsewhere/a.txt") })).await;
    assert_eq!(reply.code, Some(ErrorCode::OutsideRoot));
}
