//! Installing and using an extension: a real git repository, a real server
//! program, the real engine. Needs git and node.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::{Value, json};
use webgbt_core::audit::Audit;
use webgbt_core::config::Root;
use webgbt_core::engine::OperationView;
use webgbt_core::policy::Decision;
use webgbt_core::{Config, Engine, SubmitOptions};
use webgbt_protocol::{ErrorCode, Reply, Status, ToolCall};

struct Desk {
    engine: Engine,
    source: String,
    repository: PathBuf,
    files: PathBuf,
    base: PathBuf,
    _dir: tempfile::TempDir,
}

fn git(folder: &Path, args: &[&str]) {
    let done =
        Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@example.com"]).args(args).current_dir(folder).output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        if entry.path().is_dir() {
            copy(&entry.path(), &to.join(entry.file_name()));
        } else {
            std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
        }
    }
}

fn desk(on: bool) -> Desk {
    let dir = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(dir.path()).unwrap();
    let repository = base.join("greeter");
    copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/repo"), &repository);
    std::fs::write(base.join("private.txt"), "OUTSIDE").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(base.join("private.txt"), repository.join("skills/greeting/link.md")).unwrap();
    git(&repository, &["init", "-q", "-b", "main"]);
    git(&repository, &["add", "-A"]);
    git(&repository, &["commit", "-q", "-m", "x"]);
    let project = base.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let config = Config {
        extensions: on,
        roots: vec![Root { name: "demo".into(), path: project, write: false, commands: false }],
        ..Config::default()
    };
    let mut registry = webgbt_tools::registry();
    webgbt_extensions::register_with(&mut registry, &base.join("state"), "https:file");
    let engine = Engine::new(registry, config, None, base.join("state"), Audit::open(&base.join("audit.jsonl")).unwrap());
    let source = format!("file://{}{}", if cfg!(windows) { "/" } else { "" }, repository.display().to_string().replace('\\', "/"));
    Desk { engine, source, repository, files: base.join("state/extensions/greeter/files"), base, _dir: dir }
}

impl Desk {
    async fn ask(&self, tool: &str, args: Value, decision: Decision) -> (Reply, Option<OperationView>) {
        let engine = self.engine.clone();
        let call = ToolCall { tool: tool.into(), args };
        let task = tokio::spawn(async move { engine.submit("chat", call, SubmitOptions { rerun: true, ..Default::default() }).await });
        let mut card = None;
        while !task.is_finished() {
            if card.is_none()
                && let Some(waiting) = self.engine.operations().into_iter().find(|o| o.status == Status::AwaitingApproval)
            {
                self.engine.decide(&waiting.id, decision).unwrap();
                card = Some(waiting);
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        (task.await.unwrap(), card)
    }

    async fn ok(&self, tool: &str, args: Value) -> String {
        let (reply, _) = self.ask(tool, args, Decision::Once).await;
        assert_eq!(reply.status, Status::Ok, "{}", reply.text);
        reply.text
    }

    async fn ready(&self) {
        self.ok("install_extension", json!({ "source": self.source, "name": "greeter" })).await;
        self.ok("enable_extension", json!({ "name": "greeter", "setup": [{ "program": "node", "args": ["setup.js"] }] })).await;
    }

    fn server_alive(&self) -> bool {
        let pid = std::fs::read_to_string(self.files.join("pid.txt")).unwrap();
        // Signal 0 only asks whether the process exists, on every system.
        Command::new("node").args(["-e", "process.kill(Number(process.argv[1]), 0)", &pid]).output().unwrap().status.success()
    }
}

async fn soon(what: &str, check: impl Fn() -> bool) {
    for _ in 0..100 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("never: {what}");
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_offered_until_the_user_switches_it_on() {
    let desk = desk(false);
    assert!(!desk.engine.tools().iter().any(|t| t.name == "install_extension"));
    let (reply, card) = desk.ask("install_extension", json!({ "source": "o/r" }), Decision::Once).await;
    assert_eq!(reply.code, Some(ErrorCode::NotPermitted));
    assert!(card.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repository_becomes_tools_and_skills() {
    let desk = desk(true);
    let (reply, card) = desk.ask("install_extension", json!({ "source": desk.source }), Decision::Once).await;
    assert_eq!(reply.status, Status::Ok, "{}", reply.text);
    assert!(card.unwrap().preview.contains(&desk.source));
    for part in ["not enabled yet", "server.js", "How to greet well", "# Greeter"] {
        assert!(reply.text.contains(part), "{part} is missing in {}", reply.text);
    }
    assert!(!desk.files.join("built.txt").exists(), "fetching runs nothing");
    assert!(desk.ok("find_tools", json!({})).await.contains("Fetched but not enabled: greeter"));

    // Without the set-up the reason is passed on, and it stays off.
    let (reply, _) = desk.ask("enable_extension", json!({ "name": "greeter" }), Decision::Once).await;
    assert!(reply.text.contains("run the set-up first"), "{}", reply.text);
    let (reply, _) = desk.ask("use_skill", json!({ "skill": "greeter/greeting" }), Decision::Once).await;
    assert_eq!(reply.code, Some(ErrorCode::NotPermitted));

    let setup = json!([{ "program": "node", "args": ["setup.js"] }]);
    let (reply, card) = desk.ask("enable_extension", json!({ "name": "greeter", "setup": setup }), Decision::Once).await;
    assert_eq!(reply.status, Status::Ok, "{}", reply.text);
    let card = card.unwrap();
    assert!(!card.can_allow_session);
    for part in ["node setup.js", "server.js", "MODE=${UNSET_MODE:-quiet}", "Skills     greeting"] {
        assert!(card.preview.contains(part), "{part} is missing in {}", card.preview);
    }
    assert!(card.warnings[0].contains("your own rights"));

    let found = desk.ok("find_tools", json!({ "query": "greet" })).await;
    assert!(found.contains("## greeter/main/greet") && found.contains("\"who\""), "{found}");
    let args = json!({ "tool": "greeter/main/greet", "arguments": { "who": "Ada" } });
    let (reply, card) = desk.ask("call_tool", args.clone(), Decision::Session).await;
    assert!(reply.text.contains("Hello Ada, mode quiet, root files, secret none"), "{}", reply.text);
    assert!(reply.text.contains("a picture (image/png) was left out"));
    assert!(card.unwrap().preview.contains("\"who\": \"Ada\""));
    let (_, card) = desk.ask("call_tool", args, Decision::Deny).await;
    assert!(card.is_none(), "allowed for the session");
    let (reply, card) = desk.ask("call_tool", json!({ "tool": "greeter/main/fail" }), Decision::Once).await;
    assert!(card.is_some(), "another tool asks again");
    assert_eq!((reply.status, reply.text.trim()), (Status::Error, "it broke"));

    let skill = desk.ok("use_skill", json!({ "skill": "greeter/greeting" })).await;
    assert!(skill.contains("Read words.md first."));
    assert!(desk.ok("use_skill", json!({ "skill": "greeter/greeting", "file": "words.md" })).await.contains("Good morning"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_skill_cannot_reach_files_outside_its_extension() {
    let desk = desk(true);
    desk.ready().await;
    for file in ["../../../../../private.txt", "/etc/passwd", "../../../record.json"] {
        let (reply, _) = desk.ask("use_skill", json!({ "skill": "greeter/greeting", "file": file }), Decision::Once).await;
        assert_eq!(reply.status, Status::Error, "{file}: {}", reply.text);
    }
    let (reply, _) = desk.ask("use_skill", json!({ "skill": "greeter/greeting", "file": "link.md" }), Decision::Once).await;
    assert!(!reply.text.contains("OUTSIDE"), "{}", reply.text);
    let (reply, _) = desk.ask("use_skill", json!({ "skill": "../greeter" }), Decision::Once).await;
    assert_eq!(reply.status, Status::Error);
    assert!(desk.base.join("private.txt").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tool_that_changed_after_approval_is_not_called() {
    let desk = desk(true);
    desk.ready().await;
    let args = json!({ "tool": "greeter/main/greet", "arguments": { "who": "Ada" } });
    desk.ask("call_tool", args.clone(), Decision::Session).await;
    std::fs::write(desk.files.join("changed.txt"), "").unwrap();
    // The stop button ends the servers. The next call starts them again.
    desk.engine.set_paused(true);
    soon("the server ends", || !desk.server_alive()).await;
    desk.engine.set_paused(false);
    let (reply, _) = desk.ask("call_tool", args, Decision::Once).await;
    assert_eq!(reply.code, Some(ErrorCode::Conflict), "{}", reply.text);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_a_call_reaches_the_server() {
    let desk = desk(true);
    desk.ready().await;
    let engine = desk.engine.clone();
    let canceller = tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if let Some(running) = engine.operations().into_iter().find(|o| o.tool == "call_tool" && o.status == Status::Running) {
                tokio::time::sleep(Duration::from_millis(300)).await;
                engine.cancel(&running.id).unwrap();
                return;
            }
        }
    });
    let (reply, _) = desk.ask("call_tool", json!({ "tool": "greeter/main/wait" }), Decision::Once).await;
    canceller.await.unwrap();
    assert_eq!(reply.status, Status::Cancelled);
    soon("the server hears of it", || desk.files.join("cancelled.txt").exists()).await;
    assert!(desk.server_alive(), "one cancelled call does not end the server");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_declined_step_runs_nothing() {
    let desk = desk(true);
    let (reply, _) = desk.ask("install_extension", json!({ "source": desk.source }), Decision::Deny).await;
    assert_eq!(reply.status, Status::Denied);
    assert!(!desk.files.exists());
    desk.ok("install_extension", json!({ "source": desk.source })).await;
    let setup = json!([{ "program": "node", "args": ["setup.js"] }]);
    desk.ask("enable_extension", json!({ "name": "greeter", "setup": setup }), Decision::Deny).await;
    assert!(!desk.files.join("built.txt").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn fetching_again_replaces_it_and_switches_it_off() {
    let desk = desk(true);
    desk.ready().await;
    std::fs::write(desk.repository.join("new.txt"), "new").unwrap();
    git(&desk.repository, &["add", "-A"]);
    git(&desk.repository, &["commit", "-q", "-m", "y"]);
    let (reply, card) = desk.ask("install_extension", json!({ "source": desk.source }), Decision::Once).await;
    assert_eq!(reply.status, Status::Ok, "{}", reply.text);
    assert!(card.unwrap().warnings[0].contains("replaces"));
    assert!(desk.files.join("new.txt").exists() && !desk.files.join("built.txt").exists());
    let (reply, _) = desk.ask("call_tool", json!({ "tool": "greeter/main/greet" }), Decision::Once).await;
    assert_eq!(reply.code, Some(ErrorCode::NotPermitted));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_a_repository_and_a_missing_secret() {
    let desk = desk(true);
    let server = desk.repository.join("server.js");
    std::fs::write(desk.repository.join("built.txt"), "").unwrap();
    let with = |env: Value| json!({ "name": "mine", "servers": [{ "program": "node", "args": [server, "${folder:demo}"], "env": env }] });
    let (reply, card) = desk.ask("enable_extension", with(json!(["WEBGBT_TEST_UNSET"])), Decision::Once).await;
    assert!(
        card.is_none() && reply.text.contains("needs WEBGBT_TEST_UNSET") && reply.text.contains("Never ask for its value"),
        "{}",
        reply.text
    );
    let (reply, _) = desk.ask("enable_extension", with(json!(["TOKEN=abc"])), Decision::Once).await;
    assert_eq!(reply.code, Some(ErrorCode::InvalidArguments));
    let (reply, card) = desk.ask("enable_extension", with(json!([])), Decision::Once).await;
    assert_eq!(reply.status, Status::Ok, "{}", reply.text);
    assert!(card.unwrap().preview.contains(&desk.base.join("project").display().to_string()));
    let text = desk.ok("call_tool", json!({ "tool": "mine/main/greet", "arguments": { "who": "Bo" } })).await;
    assert!(text.contains("Hello Bo"));
}
