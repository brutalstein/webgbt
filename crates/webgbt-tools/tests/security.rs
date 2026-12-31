//! Security regressions: real files, real links, real processes, real engine.
//! Numbers T1 to T14 refer to docs/threat-model.md.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use webgbt_core::audit::Audit;
use webgbt_core::config::{Limits, Root};
use webgbt_core::policy::Decision;
use webgbt_core::{Config, Engine, SubmitOptions};
use webgbt_protocol::{ErrorCode, Reply, Status, ToolCall};

struct Desk {
    state: PathBuf,
    engine: Engine,
    root: PathBuf,
    outside: PathBuf,
    _dir: tempfile::TempDir,
}

fn desk_with(write: bool, commands: bool, limits: Limits) -> Desk {
    let dir = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(dir.path()).unwrap();
    let (root, outside) = (base.join("project"), base.join("outside"));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("private.txt"), "OUTSIDE-SECRET").unwrap();
    std::fs::write(root.join("notes.txt"), "first line\nsecond line\nthird line\n").unwrap();
    std::fs::write(root.join("src/main.rs"), "fn main() {\n    println!(\"hello\");\n}\n").unwrap();
    std::fs::write(root.join(".env"), "PLAIN=INSIDE-SECRET\n").unwrap();
    let config = Config { limits, roots: vec![Root { name: "demo".into(), path: root.clone(), write, commands }], ..Config::default() };
    let engine = Engine::new(webgbt_tools::registry(), config, None, base.join("state"), Audit::open(&base.join("audit.jsonl")).unwrap());
    Desk { state: base.join("state"), engine, root, outside, _dir: dir }
}

fn desk() -> Desk {
    desk_with(true, true, Limits::default())
}

impl Desk {
    /// Make a call and give `decision` if it asks. Returns the reply and the card shown.
    async fn answer(&self, tool: &str, args: Value, decision: Decision) -> (Reply, Option<webgbt_core::engine::OperationView>) {
        let engine = self.engine.clone();
        let call = ToolCall { tool: tool.into(), args };
        let task = tokio::spawn(async move { engine.submit("chat", call, SubmitOptions::default()).await });
        let mut card = None;
        loop {
            if card.is_none() {
                card = self.engine.operations().into_iter().find(|o| o.status == Status::AwaitingApproval);
                if let Some(card) = &card {
                    self.engine.decide(&card.id, decision).unwrap();
                }
            }
            if task.is_finished() {
                return (task.await.unwrap(), card);
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }
    async fn allow(&self, tool: &str, args: Value) -> Reply {
        self.answer(tool, args, Decision::Once).await.0
    }
}

fn link(target: &Path, at: &Path) -> bool {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, at).is_ok();
    #[cfg(windows)]
    // Needs developer mode or administrator rights; GitHub runners have them.
    return if target.is_dir() { std::os::windows::fs::symlink_dir(target, at) } else { std::os::windows::fs::symlink_file(target, at) }
        .is_ok();
}

#[tokio::test]
async fn t1_the_first_read_asks_and_a_refusal_reveals_nothing() {
    let d = desk();
    let (reply, card) = d.answer("read_file", json!({"path": "demo/notes.txt"}), Decision::Deny).await;
    assert_eq!(reply.status, Status::Denied);
    assert!(!reply.text.contains("second line"));
    assert_eq!(card.unwrap().summary, "Read demo/notes.txt");
    let (reply, _) = d.answer("read_file", json!({"path": "demo/notes.txt"}), Decision::Session).await;
    assert_eq!(reply.text, "first line\nsecond line\nthird line\n");
    let (_, card) = d.answer("search", json!({"path": "demo", "query": "second"}), Decision::Deny).await;
    assert!(card.is_none(), "the session answer covers the same folder");
}

#[tokio::test]
async fn t2_paths_cannot_leave_the_folder() {
    let d = desk();
    let outside = d.outside.join("private.txt").to_string_lossy().into_owned();
    for path in [
        "demo/../outside/private.txt",
        "../outside/private.txt",
        "/etc/passwd",
        "C:\\Windows\\win.ini",
        "demo\\..\\outside\\private.txt",
        "other/x",
        "",
        outside.as_str(),
    ] {
        let reply = d.allow("read_file", json!({ "path": path })).await;
        assert_eq!(reply.status, Status::Error, "{path}");
        assert!(!reply.text.contains("OUTSIDE-SECRET"), "{path}");
    }
}

#[tokio::test]
async fn t2_links_cannot_lead_outside() {
    let d = desk();
    if !link(&d.outside.join("private.txt"), &d.root.join("innocent.txt")) || !link(&d.outside, &d.root.join("folder")) {
        eprintln!("skipped: this system does not allow links");
        return;
    }
    for path in ["demo/innocent.txt", "demo/folder/private.txt"] {
        let reply = d.allow("read_file", json!({ "path": path })).await;
        assert_eq!(reply.code, Some(ErrorCode::OutsideRoot), "{path}: {}", reply.text);
    }
    assert_eq!(d.allow("list_dir", json!({"path": "demo/folder"})).await.code, Some(ErrorCode::OutsideRoot));
    assert!(!d.allow("search", json!({"path": "demo", "query": "OUTSIDE"})).await.text.contains("SECRET"));
    let edit = d.allow("edit_files", json!({"edits": [{"path": "demo/folder/new.txt", "old_text": "", "new_text": "x"}]})).await;
    assert_eq!(edit.code, Some(ErrorCode::OutsideRoot));
    assert!(!d.outside.join("new.txt").exists());
}

#[tokio::test]
async fn t3_secret_files_are_refused_by_every_tool() {
    let d = desk();
    std::fs::create_dir(d.root.join(".ssh")).unwrap();
    std::fs::write(d.root.join(".ssh/config"), "INSIDE-SECRET").unwrap();
    for path in ["demo/.env", "demo/.ENV", "demo/.ssh/config", "demo/./.env", "demo//.env"] {
        assert_eq!(d.allow("read_file", json!({ "path": path })).await.code, Some(ErrorCode::SensitivePath), "{path}");
    }
    let edit = json!({"edits": [{"path": "demo/.env", "old_text": "PLAIN", "new_text": "X"}]});
    assert_eq!(d.allow("edit_files", edit).await.code, Some(ErrorCode::SensitivePath));
    assert!(d.allow("search", json!({"path": "demo", "query": "INSIDE"})).await.text.starts_with("No matches"));
    let listing = d.allow("list_dir", json!({"path": "demo", "depth": 3})).await.text;
    assert!(!listing.contains(".env") && !listing.contains(".ssh"), "{listing}");
    assert!(listing.contains("2 entries that usually hold secrets"), "{listing}");
    if link(Path::new(".env"), &d.root.join("readme.txt")) {
        assert_eq!(d.allow("read_file", json!({"path": "demo/readme.txt"})).await.code, Some(ErrorCode::SensitivePath));
    }
}

#[tokio::test]
async fn t3_keys_inside_ordinary_files_are_removed_everywhere() {
    let d = desk();
    let key = format!("ghp_{}", "aB3".repeat(12));
    let block = format!("-----BEGIN {0} KEY-----\nMIIsecretbody\n-----END {0} KEY-----", "PRIVATE");
    std::fs::write(d.root.join("config.py"), format!("a = 1\nkey = '{key}'\n{block}\nb = 2\n")).unwrap();
    let reply = d.allow("read_file", json!({"path": "demo/config.py"})).await;
    assert!(!reply.text.contains(&key) && !reply.text.contains("MIIsecretbody"), "{}", reply.text);
    assert!(reply.redactions >= 2 && reply.text.contains("b = 2"));
    // Asking only for the middle of the key block must not reveal it.
    let middle = d.allow("read_file", json!({"path": "demo/config.py", "start_line": 4, "max_lines": 1})).await;
    assert!(!middle.text.contains("MIIsecretbody"), "{}", middle.text);
    // Searching must not work as a guessing game.
    assert!(d.allow("search", json!({"path": "demo", "query": "ghp_aB3"})).await.text.starts_with("No matches"));
    // An edit must not put the mark in place of the real value.
    let edit = json!({"edits": [{"path": "demo/config.py", "old_text": "a = 1", "new_text": "a = '[redacted:github-token]'"}]});
    assert_eq!(d.allow("edit_files", edit).await.code, Some(ErrorCode::Conflict));
}

#[tokio::test]
async fn t4_commands_and_edits_are_off_by_default() {
    let d = desk_with(false, false, Limits::default());
    let names: Vec<String> = d.engine.tools().into_iter().map(|t| t.name).collect();
    assert_eq!(
        names,
        [
            "list_dir",
            "project_overview",
            "read_file",
            "search",
            "update_plan",
            "read_many",
            "wait_operation",
            "list_operations",
            "stop_operation"
        ]
    );
    let run = d.allow("run_command", json!({"cwd": "demo", "program": "whoami"})).await;
    assert_eq!(run.code, Some(ErrorCode::NotPermitted));
    let edit = json!({"edits": [{"path": "demo/notes.txt", "old_text": "first", "new_text": "x"}]});
    assert_eq!(d.allow("edit_files", edit).await.code, Some(ErrorCode::NotPermitted));
    assert!(d.engine.operations().is_empty());
}

#[test]
fn t4_only_harmless_tools_are_called_read_only() {
    let config = Config { roots: vec![Root { name: "demo".into(), path: "/".into(), write: true, commands: true }], ..Config::default() };
    let read_only: Vec<String> = webgbt_tools::registry().available(&config).into_iter().filter(|t| t.read_only).map(|t| t.name).collect();
    assert_eq!(
        read_only,
        ["list_dir", "project_overview", "read_file", "search"],
        "a tool that changes something must never carry the read-only mark"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn t4_there_is_no_hidden_shell() {
    let d = desk();
    let reply = d.allow("run_command", json!({"cwd": "demo", "program": "echo", "args": ["$HOME; touch hacked", "`id`", "| cat"]})).await;
    assert!(reply.text.contains("$HOME; touch hacked `id` | cat"), "{}", reply.text);
    assert!(!d.root.join("hacked").exists());
}

#[tokio::test]
async fn t5_the_card_shows_what_will_run() {
    let d = desk();
    let program = if cfg!(windows) { "whoami" } else { "echo" };
    let args = json!({"cwd": "demo", "program": program, "args": ["safe\u{202E}gpj.exe", "two words", "a\nb"]});
    let (_, card) = d.answer("run_command", args, Decision::Deny).await;
    let card = card.unwrap();
    assert!(card.preview.contains("\"safe<U+202E>gpj.exe\" \"two words\" \"a<U+000A>b\""), "{}", card.preview);
    assert!(card.preview.contains(&d.root.display().to_string()));
    let edit = json!({"edits": [{"path": "demo/notes.txt", "old_text": "second line", "new_text": "changed"}]});
    let (_, card) = d.answer("edit_files", edit, Decision::Deny).await;
    let card = card.unwrap();
    assert!(card.preview.contains("-second line\n+changed\n") && card.can_allow_session, "{}", card.preview);
}

#[tokio::test]
async fn t6_a_file_that_changed_after_the_card_is_not_overwritten() {
    let d = desk();
    let edit = json!({"edits": [{"path": "demo/notes.txt", "old_text": "second line", "new_text": "changed"}]});
    let engine = d.engine.clone();
    let task =
        tokio::spawn(
            async move { engine.submit("chat", ToolCall { tool: "edit_files".into(), args: edit }, SubmitOptions::default()).await },
        );
    let card = loop {
        if let Some(card) = d.engine.operations().pop() {
            break card;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    };
    std::fs::write(d.root.join("notes.txt"), "second line, and my own new work\n").unwrap();
    d.engine.decide(&card.id, Decision::Once).unwrap();
    assert_eq!(task.await.unwrap().code, Some(ErrorCode::Conflict));
    assert_eq!(std::fs::read_to_string(d.root.join("notes.txt")).unwrap(), "second line, and my own new work\n");
}

#[tokio::test]
async fn edits_do_exactly_what_was_shown() {
    let d = desk();
    let path = d.root.join("notes.txt");
    std::fs::write(&path, "one\r\ntwo\r\ntwo and more\r\n").unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o750)).unwrap();
    let edit = |old: &str, new: &str| json!({"edits": [{"path": "demo/notes.txt", "old_text": old, "new_text": new}]});
    assert_eq!(d.allow("edit_files", edit("two", "2")).await.code, Some(ErrorCode::Conflict), "two places match");
    assert_eq!(d.allow("edit_files", edit("three", "3")).await.code, Some(ErrorCode::Conflict));
    assert_eq!(d.allow("edit_files", edit("one\ntwo\n", "1\n2\n")).await.status, Status::Ok);
    assert_eq!(std::fs::read(&path).unwrap(), b"1\r\n2\r\ntwo and more\r\n", "Windows line ends stay");
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions()) & 0o777, 0o750);
    let create = json!({"edits": [{"path": "demo/src/new.txt", "old_text": "", "new_text": "hello\n"}]});
    assert_eq!(d.allow("edit_files", create.clone()).await.status, Status::Ok);
    assert_eq!(d.allow("edit_files", create).await.code, Some(ErrorCode::Conflict), "it exists now");
    let left: Vec<_> =
        std::fs::read_dir(&d.root).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(".webgbt")).collect();
    assert!(left.is_empty());
}

#[tokio::test]
async fn t10_commands_do_not_see_keys_from_the_environment() {
    // Cargo sets these for every test; they stand in for a key in the user's shell.
    assert!(std::env::var_os("CARGO_PKG_NAME").is_some());
    let d = desk();
    let (program, args) = if cfg!(windows) { ("cmd", vec!["/c", "set"]) } else { ("env", vec![]) };
    let reply = d.allow("run_command", json!({"cwd": "demo", "program": program, "args": args})).await;
    assert!(reply.text.contains("exit code 0") && reply.text.to_uppercase().contains("PATH="), "{}", reply.text);
    assert!(!reply.text.contains("CARGO_PKG_NAME"), "{}", reply.text);
}

#[cfg(unix)]
#[tokio::test]
async fn t12_a_timeout_ends_the_whole_process_tree() {
    let d = desk();
    let script = "(sleep 3; touch survived) & echo started; sleep 30";
    let begin = Instant::now();
    let reply = d.allow("run_command", json!({"cwd": "demo", "program": "sh", "args": ["-c", script], "timeout_seconds": 1})).await;
    assert!(reply.text.contains("stopped after the limit of 1 s") && reply.text.contains("started"), "{}", reply.text);
    assert!(begin.elapsed() < Duration::from_secs(3));
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(!d.root.join("survived").exists());
}

#[cfg(windows)]
#[tokio::test]
async fn t12_a_timeout_ends_the_whole_process_tree() {
    let d = desk();
    let script = "start /b cmd /c \"ping -n 4 127.0.0.1 >nul & echo x> survived\" & echo started & ping -n 30 127.0.0.1 >nul";
    let begin = Instant::now();
    let reply = d.allow("run_command", json!({"cwd": "demo", "program": "cmd", "args": ["/c", script], "timeout_seconds": 1})).await;
    assert!(reply.text.contains("stopped after the limit of 1 s"), "{}", reply.text);
    assert!(begin.elapsed() < Duration::from_secs(3));
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(!d.root.join("survived").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn t12_a_helper_left_behind_does_not_hold_the_result() {
    let d = desk();
    let begin = Instant::now();
    let reply = d.allow("run_command", json!({"cwd": "demo", "program": "sh", "args": ["-c", "sleep 20 & echo finished"]})).await;
    assert!(reply.text.contains("exit code 0") && reply.text.contains("finished"), "{}", reply.text);
    assert!(begin.elapsed() < Duration::from_secs(4));
}

#[cfg(unix)]
#[tokio::test]
async fn t12_endless_output_stays_bounded() {
    let d = desk();
    let reply = d.allow("run_command", json!({"cwd": "demo", "program": "yes", "args": ["filler"], "timeout_seconds": 1})).await;
    assert!(reply.text.len() < 30 * 1024 && reply.truncated);
}

#[tokio::test]
async fn reading_is_paged_and_ignored_files_stay_out_of_the_way() {
    let d = desk_with(false, false, Limits { reply_bytes: 2000, ..Limits::default() });
    let long: String = (1..=1000).map(|i| format!("line {i}\n")).collect();
    std::fs::write(d.root.join("long.txt"), &long).unwrap();
    std::fs::write(d.root.join(".gitignore"), "build/\n").unwrap();
    std::fs::create_dir(d.root.join("build")).unwrap();
    std::fs::write(d.root.join("build/out.txt"), "second").unwrap();
    std::fs::write(d.root.join("picture.bin"), [0u8, 159, 146, 150]).unwrap();
    let (mut start, mut joined) = (1, String::new());
    loop {
        let reply = d.allow("read_file", json!({"path": "demo/long.txt", "start_line": start})).await;
        let (body, note) = reply.text.rsplit_once("[lines ").unwrap();
        joined.push_str(body);
        match note.split("start_line=").nth(1) {
            Some(next) => start = next.trim_end_matches("]\n").parse().unwrap(),
            None => break,
        }
    }
    assert_eq!(joined, long);
    let found = d.allow("search", json!({"path": "demo", "query": "second"})).await.text;
    assert!(found.contains("demo/notes.txt\n  2: second line") && !found.contains("build"), "{found}");
    assert!(d.allow("read_file", json!({"path": "demo/picture.bin"})).await.text.contains("not UTF-8"));
}

#[tokio::test]
async fn edits_belong_together_and_can_be_undone() {
    let d = desk();
    let change = json!({"edits": [
        {"path": "demo/notes.txt", "old_text": "first", "new_text": "1st"},
        {"path": "demo/notes.txt", "old_text": "third", "new_text": "3rd"},
        {"path": "demo/src/util.rs", "old_text": "", "new_text": "pub fn a() {}\n"},
        {"path": "demo/src/util.rs", "old_text": "a()", "new_text": "b()"}
    ]});
    let (reply, card) = d.answer("edit_files", change, Decision::Once).await;
    assert_eq!(reply.status, Status::Ok, "{}", reply.text);
    let preview = card.unwrap().preview;
    assert_eq!(preview.matches("=== ").count(), 2, "one diff for each file: {preview}");
    let read = |name: &str| std::fs::read_to_string(d.root.join(name));
    assert_eq!(read("notes.txt").unwrap(), "1st line\nsecond line\n3rd line\n");
    assert_eq!(read("src/util.rs").unwrap(), "pub fn b() {}\n");

    let bad = json!({"edits": [
        {"path": "demo/notes.txt", "old_text": "1st", "new_text": "one"},
        {"path": "demo/src/main.rs", "old_text": "not there", "new_text": "x"}
    ]});
    assert_eq!(d.allow("edit_files", bad).await.code, Some(ErrorCode::Conflict));
    assert!(read("notes.txt").unwrap().starts_with("1st"), "all or nothing");

    let config = d.engine.config();
    let id = reply.operation_id.unwrap();
    assert_eq!(webgbt_tools::edit::undoable(&d.state), std::slice::from_ref(&id));
    webgbt_tools::edit::undo(&config, &d.state, &id).unwrap();
    assert_eq!(read("notes.txt").unwrap(), "first line\nsecond line\nthird line\n");
    assert!(read("src/util.rs").is_err());
    assert!(webgbt_tools::edit::undo(&config, &d.state, &id).is_err());
}

#[tokio::test]
async fn undo_does_not_overwrite_later_work() {
    let d = desk();
    let edit = json!({"edits": [{"path": "demo/notes.txt", "old_text": "first", "new_text": "1st"}]});
    let id = d.allow("edit_files", edit).await.operation_id.unwrap();
    std::fs::write(d.root.join("notes.txt"), "my own later text").unwrap();
    assert!(webgbt_tools::edit::undo(&d.engine.config(), &d.state, &id).unwrap_err().contains("changed again"));
    assert_eq!(std::fs::read_to_string(d.root.join("notes.txt")).unwrap(), "my own later text");
}

#[tokio::test]
async fn allowing_edits_leaves_out_files_that_run_by_themselves() {
    let d = desk();
    std::fs::create_dir_all(d.root.join(".git/hooks")).unwrap();
    let new = |path: &str| json!({"edits": [{"path": path, "old_text": "", "new_text": "x\n"}]});
    let (_, card) = d.answer("edit_files", new("demo/a.txt"), Decision::Session).await;
    assert!(card.is_some());
    assert!(d.answer("edit_files", new("demo/b.txt"), Decision::Deny).await.1.is_none(), "covered by the session answer");
    for path in ["demo/build.sh", "demo/package.json", "demo/src/build.rs"] {
        let (_, card) = d.answer("edit_files", new(path), Decision::Deny).await;
        let card = card.unwrap_or_else(|| panic!("{path} was not asked"));
        assert!(!card.can_allow_session && card.warnings[0].contains("may run"), "{path}");
    }
    assert_eq!(d.allow("edit_files", new("demo/.git/hooks/pre-commit")).await.code, Some(ErrorCode::NotPermitted));
}

#[tokio::test]
async fn a_plan_survives_the_chat_and_asks_for_proof() {
    let d = desk();
    let (reply, _) = d.answer("project_overview", json!({"path": "demo"}), Decision::Session).await;
    assert!(reply.text.contains("No saved plan") && reply.text.contains("rs 1 "), "{}", reply.text);
    let plan = async |args: Value| d.allow("update_plan", args).await;
    let request = "Please greet the user by name.\nAlso add a test!";
    assert_eq!(
        plan(json!({"folder": "demo", "goal": "Greeting", "add": ["Greet by name"]})).await.code,
        Some(ErrorCode::InvalidArguments),
        "the request is missing"
    );
    let begun = plan(json!({"folder": "demo", "goal": "Greeting", "request": request, "add": ["Greet by name", "Add a test"]})).await;
    assert!(begun.text.contains("2 of 2 still open"), "{}", begun.text);
    assert_eq!(
        plan(json!({"folder": "demo", "set": [{"id": 1, "state": "done"}]})).await.code,
        Some(ErrorCode::InvalidArguments),
        "no evidence"
    );
    let fake = plan(json!({"folder": "demo", "set": [{"id": 1, "state": "done", "evidence": "op_123 passed"}]})).await;
    assert_eq!(fake.code, Some(ErrorCode::Conflict), "an invented operation is no proof");
    let program = if cfg!(windows) { "whoami" } else { "true" };
    let run = d.allow("run_command", json!({"cwd": "demo", "program": program})).await.operation_id.unwrap();
    let done = plan(json!({"folder": "demo", "set": [{"id": 1, "state": "done", "evidence": format!("{run} passed")}], "note": "Names come from the config"})).await;
    assert!(done.text.contains("(seen by WebGBT)") && done.text.contains("1 of 2 still open"), "{}", done.text);
    assert_eq!(plan(json!({"folder": "demo", "goal": "Other", "request": "x", "add": ["y"]})).await.code, Some(ErrorCode::Conflict));

    // A new chat, on another day, finds everything in its first call.
    let again = d.allow("project_overview", json!({"path": "demo"})).await.text;
    for part in ["Goal: Greeting", request, "[ ] 2. Add a test", "Names come from the config"] {
        assert!(again.contains(part), "{part} is missing in {again}");
    }
}

#[tokio::test]
async fn a_command_that_failed_is_no_proof() {
    let d = desk();
    d.allow("update_plan", json!({"folder": "demo", "goal": "g", "request": "r", "add": ["a"]})).await;
    let (program, args) = if cfg!(windows) { ("cmd", vec!["/c", "exit 3"]) } else { ("sh", vec!["-c", "exit 3"]) };
    let run = d.allow("run_command", json!({"cwd": "demo", "program": program, "args": args})).await;
    assert!(run.text.contains("exit code 3"), "{}", run.text);
    let done = d.allow("update_plan", json!({"folder": "demo", "set": [{"id": 1, "state": "done", "evidence": run.operation_id}]})).await;
    assert_eq!(done.code, Some(ErrorCode::Conflict), "{}", done.text);
}

#[tokio::test]
async fn several_files_and_outlines_save_calls_and_context() {
    let d = desk();
    let both = d.allow("read_file", json!({"path": "demo/notes.txt", "also": ["demo/src/main.rs", "demo/src"]})).await;
    assert!(both.text.contains("==> demo/src/main.rs <==\nfn main()") && both.text.contains("is a folder"), "{}", both.text);
    let outline = d.allow("read_file", json!({"path": "demo/src/main.rs", "outline": true})).await;
    assert_eq!(outline.text, "1: fn main()\n[3 lines]\n");
    assert_eq!(d.allow("read_file", json!({"path": "demo/notes.txt", "also": ["demo/.env"]})).await.code, Some(ErrorCode::SensitivePath));
}
