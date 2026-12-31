use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

use process_wrap::tokio::{ChildWrapper, CommandWrap, KillOnDrop};
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use webgbt_core::config::Root;
use webgbt_core::tool::{Capability, Context, Lane, Need, Output, Plan, RunFuture, Shorten, Tool};
use webgbt_core::{Config, display};
use webgbt_protocol::{ErrorCode, ToolError, ToolSpec};

use crate::{blocking_failed, parse, paths};

const HEAD_BYTES: usize = 256 * 1024;
const TAIL_BYTES: usize = 768 * 1024;
const MAX_ARGS: usize = 200;
const MAX_ARG_BYTES: usize = 24 * 1024;
const MAX_INPUT_BYTES: usize = 1024 * 1024;
/// Of a running command's output, shown while it runs.
const LIVE_BYTES: usize = 4 * 1024;

/// Longer than any computer stays on.
const FOREVER: Duration = Duration::from_secs(10 * 365 * 86_400);

pub struct RunCommand;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    cwd: String,
    program: String,
    #[serde(default)]
    args: Vec<String>,
    input: Option<String>,
    timeout_seconds: Option<u64>,
    #[serde(default)]
    background: bool,
}

/// Everything needed to start one program.
#[derive(Clone)]
pub struct CommandPlan {
    pub program: PathBuf,
    /// Size and time of the program file when it was shown to the user.
    stamp: Option<(u64, SystemTime)>,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// Text for the program's standard input.
    pub input: Option<String>,
    /// `None` runs until it is stopped.
    pub timeout: Option<Duration>,
    pub env: Vec<(OsString, OsString)>,
}

impl CommandPlan {
    /// `folder` limits where a relative program path may lead.
    pub fn new(
        program: &str,
        args: Vec<String>,
        cwd: &Path,
        folder: &Root,
        timeout: Duration,
        env_pass: &[String],
    ) -> Result<Self, ToolError> {
        let program = find_program(program, cwd, folder)?;
        Ok(Self {
            stamp: stamp(&program),
            program,
            args,
            cwd: cwd.into(),
            input: None,
            timeout: Some(timeout),
            env: environment(env_pass, std::env::vars_os()),
        })
    }

    pub fn line(&self) -> String {
        let program = self.program.to_string_lossy();
        std::iter::once(program.as_ref()).chain(self.args.iter().map(String::as_str)).map(display::argument).collect::<Vec<_>>().join(" ")
    }

    /// Start it so that it and everything it starts can be ended together.
    pub fn spawn(&self, stdin: Stdio, stdout: Stdio, stderr: Stdio) -> Result<Box<dyn ChildWrapper>, ToolError> {
        if stamp(&self.program) != self.stamp {
            return Err(ToolError::new(ErrorCode::Conflict, "The program file changed after the request was made. Nothing was run."));
        }
        let mut command = CommandWrap::with_new(&self.program, |command| {
            command.args(&self.args).current_dir(&self.cwd).env_clear().envs(self.env.iter().cloned());
            command.stdin(stdin).stdout(stdout).stderr(stderr);
        });
        command.wrap(KillOnDrop);
        #[cfg(unix)]
        command.wrap(process_wrap::tokio::ProcessGroup::leader());
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.wrap(process_wrap::tokio::CreationFlags(CREATE_NO_WINDOW));
            command.wrap(process_wrap::tokio::JobObject);
        }
        // Dropping `command` here closes our copies of the child's pipes.
        command.spawn().map_err(|e| ToolError::new(ErrorCode::Failed, format!("The program could not be started: {e}")))
    }
}

impl Tool for RunCommand {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "run_command".into(),
            version: 1,
            title: "Run a command".into(),
            description: "Run one program with arguments in a folder and return its output. For pipes, redirects or variables \
                          run a shell: bash -c, or powershell -NoProfile -Command. Use background for servers and watchers."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "cwd": { "type": "string", "description": "Folder to run in, like demo/app" },
                    "program": { "type": "string", "description": "Like git, or ./gradlew" },
                    "args": { "type": "array", "items": { "type": "string" } },
                    "input": { "type": "string", "description": "Text for standard input, like a script for python -" },
                    "timeout_seconds": { "type": "integer", "minimum": 1, "description": "Default 600" },
                    "background": { "type": "boolean", "description": "Keep it running and return at once" }
                },
                "required": ["cwd", "program"],
                "additionalProperties": false
            }),
            read_only: false,
            destructive: true,
        }
    }
    fn need(&self) -> Need {
        Need::Command
    }

    fn plan(&self, config: &Arc<Config>, args: Value) -> Result<Plan, ToolError> {
        let args: Args = parse(args)?;
        let invalid = |text: &str| ToolError::new(ErrorCode::InvalidArguments, text);
        if args.args.len() > MAX_ARGS
            || args.args.iter().map(String::len).sum::<usize>() > MAX_ARG_BYTES
            || args.input.as_ref().is_some_and(|input| input.len() > MAX_INPUT_BYTES)
        {
            return Err(invalid("There are too many arguments, or they are too long."));
        }
        if args.args.iter().any(|a| a.contains('\0')) || args.program.contains('\0') {
            return Err(invalid("Arguments cannot contain a zero byte."));
        }
        let place = paths::existing(config, &args.cwd)?;
        let cwd = place.absolute();
        if !cwd.is_dir() {
            return Err(invalid("cwd is not a folder."));
        }
        let program = find_program(&args.program, &cwd, &place.root)?;
        let limits = &config.limits;
        let timeout = args.timeout_seconds.unwrap_or(limits.command_seconds).clamp(1, limits.max_command_seconds);

        let mut line: Vec<String> = vec![display::argument(&args.program)];
        line.extend(args.args.iter().map(|a| display::argument(a)));
        let line = line.join(" ");
        let mut preview = format!("Command   {line}\nFolder    {}\nProgram   {}\n", cwd.display(), program.display());
        if let Ok(target) = dunce::canonicalize(&program)
            && target != program
        {
            preview.push_str(&format!("Links to  {}\n", target.display()));
        }
        match args.background {
            true => preview.push_str("Runs until it is stopped"),
            false => preview.push_str(&format!("Stops after {timeout} s")),
        }
        if let Some(input) = &args.input {
            preview.push_str(&format!("\nInput\n{input}"));
        }

        let mut warnings = vec!["This runs with your own rights. It can reach files outside the folder, and the internet.".to_string()];
        if program.starts_with(&place.root.path) {
            warnings.push("The program itself is a file in the opened folder.".into());
        }
        if args.input.is_some() || runs_inline_code(&args.program, &args.args) {
            warnings.push("This may contain a script that will be run. Read all of it.".into());
        }

        let mut argv = vec![program.to_string_lossy().into_owned()];
        argv.extend(args.args.iter().cloned());
        // A permission for the session holds for exactly this input.
        argv.extend(args.input.iter().map(|input| format!("< {input}")));
        Ok(Plan {
            capability: Capability::Command { root: place.root.name.clone(), cwd: place.shown(), argv },
            summary: format!("Run {} in {}", display::shorten(&line, 200), place.shown()),
            preview,
            warnings,
            data: Box::new(CommandPlan {
                stamp: stamp(&program),
                program,
                args: args.args,
                cwd,
                input: args.input,
                timeout: (!args.background).then_some(Duration::from_secs(timeout)),
                env: environment(&limits.env_pass, std::env::vars_os()),
            }),
        })
    }

    fn lane(&self, plan: &Plan) -> Lane {
        let endless = plan.data.downcast_ref::<CommandPlan>().is_some_and(|plan| plan.timeout.is_none());
        if endless { Lane::Background } else { Lane::Command }
    }

    fn run<'a>(&'a self, context: Context, plan: &'a Plan) -> RunFuture<'a> {
        Box::pin(async move {
            let plan = plan.data.downcast_ref::<CommandPlan>().ok_or_else(blocking_failed)?;
            execute(plan, context).await
        })
    }
}

fn stamp(program: &Path) -> Option<(u64, SystemTime)> {
    let metadata = std::fs::metadata(program).ok()?;
    Some((metadata.len(), metadata.modified().ok()?))
}

/// Resolve before starting, so the card shows the file that will run. Bare
/// names come from absolute `PATH` entries only and never from the current
/// folder, which Windows would otherwise search first. The path is kept as
/// found: rustup and Python environments depend on the name they are called by.
fn find_program(name: &str, cwd: &Path, root: &Root) -> Result<PathBuf, ToolError> {
    let missing = || ToolError::new(ErrorCode::NotFound, format!("The program {} was not found.", display::argument(name)));
    if name.is_empty() {
        return Err(missing());
    }
    if name.contains(['/', '\\']) {
        let path = Path::new(name);
        if path.is_absolute() {
            return which::which_in_global(path, None::<OsString>)
                .ok()
                .and_then(|mut found| found.next())
                .or_else(|| path.is_file().then(|| path.to_path_buf()))
                .ok_or_else(missing);
        }
        if path
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir | std::path::Component::Prefix(_) | std::path::Component::RootDir))
        {
            return Err(ToolError::new(ErrorCode::OutsideRoot, "A relative program path cannot contain '..'."));
        }
        let clean: PathBuf = path.components().filter(|part| matches!(part, std::path::Component::Normal(_))).collect();
        let full = cwd.join(clean);
        if !full.starts_with(&root.path) {
            return Err(missing());
        }
        return which::which(&full).map_err(|_| missing());
    }
    let absolute: Vec<PathBuf> =
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).filter(|entry| entry.is_absolute()).collect();
    let search = std::env::join_paths(absolute).map_err(|_| missing())?;
    which::which_in_global(name, Some(search)).ok().and_then(|mut found| found.next()).ok_or_else(missing)
}

fn runs_inline_code(program: &str, args: &[String]) -> bool {
    let name = program.rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name).trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    let any = |flags: &[&str]| args.iter().any(|a| flags.contains(&a.to_lowercase().as_str()));
    match name {
        "sh" | "bash" | "zsh" | "dash" | "fish" | "ksh" => {
            args.iter().any(|a| a.starts_with('-') && !a.starts_with("--") && a.contains('c'))
        }
        "cmd" => any(&["/c", "/k", "/r"]),
        "powershell" | "pwsh" => !args.is_empty(),
        "python" | "py" => any(&["-c"]),
        "node" | "deno" | "bun" => any(&["-e", "--eval", "-p", "--print", "eval"]),
        "perl" | "ruby" => any(&["-e"]),
        _ => false,
    }
}

/// A fresh environment with only what ordinary tools need. Keys and tokens in
/// the user's environment are left out unless the user names them.
fn environment(extra: &[String], current: impl Iterator<Item = (OsString, OsString)>) -> Vec<(OsString, OsString)> {
    const KEEP: &[&str] = &[
        "PATH",
        "HOME",
        "USER",
        "LOGNAME",
        "SHELL",
        "LANG",
        "LANGUAGE",
        "TZ",
        "TMPDIR",
        "TEMP",
        "TMP",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_DATA_HOME",
        "XDG_RUNTIME_DIR",
        "SYSTEMROOT",
        "SYSTEMDRIVE",
        "WINDIR",
        "COMSPEC",
        "PATHEXT",
        "USERPROFILE",
        "USERNAME",
        "APPDATA",
        "LOCALAPPDATA",
        "PROGRAMDATA",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "PROGRAMW6432",
        "COMMONPROGRAMFILES",
        "HOMEDRIVE",
        "HOMEPATH",
        "NUMBER_OF_PROCESSORS",
        "PROCESSOR_ARCHITECTURE",
        "OS",
        "PUBLIC",
        "ALLUSERSPROFILE",
        "CARGO_HOME",
        "RUSTUP_HOME",
        "RUSTUP_TOOLCHAIN",
        "CODEX_HOME",
        "GOPATH",
        "GOROOT",
        "JAVA_HOME",
        "ANDROID_HOME",
        "VIRTUAL_ENV",
        "CONDA_PREFIX",
        "NVM_DIR",
        "VOLTA_HOME",
        "PNPM_HOME",
        "DOTNET_ROOT",
        "HOMEBREW_PREFIX",
        "SDKROOT",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
    ];
    let mut env: Vec<(OsString, OsString)> = current
        .filter(|(name, _)| {
            let name = name.to_string_lossy().to_uppercase();
            KEEP.contains(&name.as_str()) || name.starts_with("LC_") || extra.iter().any(|e| e.to_uppercase() == name)
        })
        .collect();
    env.push(("TERM".into(), "dumb".into()));
    env.push(("NO_COLOR".into(), "1".into()));
    env
}

/// Run to the end and collect the output.
pub async fn execute(plan: &CommandPlan, context: Context) -> Result<Output, ToolError> {
    let failed = |e: std::io::Error| ToolError::new(ErrorCode::Failed, format!("Cannot capture output: {e}"));
    // One pipe for both streams keeps their real order.
    let (reader, writer) = std::io::pipe().map_err(failed)?;
    let second = writer.try_clone().map_err(failed)?;
    let stdin = match &plan.input {
        None => Stdio::null(),
        Some(input) => {
            let (source, mut sink) = std::io::pipe().map_err(failed)?;
            let input = input.clone();
            // A program that does not read its input must not hold anything up.
            std::thread::spawn(move || sink.write_all(input.as_bytes()));
            source.into()
        }
    };
    let mut child = plan.spawn(stdin, writer.into(), second.into())?;
    let started = Instant::now();
    let capture = Arc::new(Mutex::new(Capture::default()));
    let (closed, mut end) = tokio::sync::oneshot::channel::<()>();
    context.live.show({
        let capture = capture.clone();
        move || clean(&capture.lock().unwrap_or_else(|e| e.into_inner()).last(LIVE_BYTES))
    });
    std::thread::spawn({
        let capture = capture.clone();
        move || {
            capture_all(reader, &capture);
            let _ = closed.send(());
        }
    });

    // Wait for the program itself. Helpers it left behind are ended with it.
    let mut success = false;
    let outcome = tokio::select! {
        status = child.inner_mut().wait() => match status {
            Ok(status) => {
                success = status.success();
                describe(status)
            }
            Err(e) => format!("the exit code is unknown ({e})"),
        },
        () = tokio::time::sleep(plan.timeout.unwrap_or(FOREVER)) => {
            format!("stopped after the limit of {} s", plan.timeout.unwrap_or(FOREVER).as_secs())
        }
        () = context.cancel.cancelled() => "stopped".to_string(),
    };
    let elapsed = started.elapsed();
    let _ = child.start_kill();
    let _ = tokio::time::timeout(Duration::from_secs(5), child.inner_mut().wait()).await;
    let _ = tokio::time::timeout(Duration::from_secs(1), &mut end).await;

    let body = capture.lock().unwrap_or_else(|e| e.into_inner()).text();
    let body = clean(&body);
    let mut text = format!("[{outcome}, {:.1} s]\n", elapsed.as_secs_f64());
    text.push_str(if body.trim().is_empty() { "[no output]\n" } else { &body });
    Ok(Output { ok: success, text, shorten: Shorten::HeadTail, truncated: false, redactions: 0 })
}

fn describe(status: std::process::ExitStatus) -> String {
    if let Some(code) = status.code() {
        return format!("exit code {code}");
    }
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return format!("ended by signal {signal}");
    }
    "ended without an exit code".into()
}

/// Bounded memory for output of any length: the first part and the last part.
#[derive(Default)]
struct Capture {
    head: Vec<u8>,
    tail: VecDeque<u8>,
    dropped: u64,
}

impl Capture {
    fn push(&mut self, data: &[u8]) {
        let room = HEAD_BYTES.saturating_sub(self.head.len()).min(data.len());
        self.head.extend_from_slice(&data[..room]);
        self.tail.extend(&data[room..]);
        let over = self.tail.len().saturating_sub(TAIL_BYTES);
        self.tail.drain(..over);
        self.dropped += over as u64;
    }

    fn text(&self) -> String {
        let tail: Vec<u8> = self.tail.iter().copied().collect();
        if self.dropped == 0 {
            return String::from_utf8_lossy(&[self.head.as_slice(), &tail].concat()).into_owned();
        }
        format!("{}\n[… {} bytes were not kept …]\n{}", String::from_utf8_lossy(&self.head), self.dropped, String::from_utf8_lossy(&tail))
    }
}

impl Capture {
    /// The last whole lines, within `most` bytes.
    fn last(&self, most: usize) -> String {
        let all = self.head.len() + self.tail.len();
        let bytes: Vec<u8> = self.head.iter().chain(&self.tail).copied().skip(all.saturating_sub(most)).collect();
        let text = String::from_utf8_lossy(&bytes);
        match text.split_once('\n') {
            // The first line is cut, and half a secret would not be recognised.
            Some((_, rest)) if all > most => rest.to_string(),
            _ if all > most => String::new(),
            _ => text.into_owned(),
        }
    }
}

fn capture_all(mut reader: impl Read, capture: &Mutex<Capture>) {
    let mut buffer = [0u8; 64 * 1024];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => capture.lock().unwrap_or_else(|e| e.into_inner()).push(&buffer[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
}

/// Drop colour codes and overwritten progress lines: they cost context and say nothing.
fn clean(text: &str) -> String {
    static CODES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])").expect("valid"));
    let plain = CODES.replace_all(text, "");
    let mut out = String::with_capacity(plain.len());
    for line in plain.split_inclusive('\n') {
        let (body, end) = line.strip_suffix('\n').map_or((line, ""), |body| (body, "\n"));
        let body = body.trim_end_matches('\r');
        out.push_str(body.rsplit('\r').next().unwrap_or(body));
        out.push_str(end);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_and_progress_bars_are_removed() {
        assert_eq!(clean("\x1b[31mred\x1b[0m\r\n10%\r50%\r100%\ndone"), "red\n100%\ndone");
        assert_eq!(clean("\x1b]0;title\x07text"), "text");
    }

    #[test]
    fn capture_keeps_both_ends_in_bounded_memory() {
        let mut capture = Capture::default();
        capture.push(b"first ");
        for _ in 0..100 {
            capture.push(&[b'x'; 100_000]);
        }
        capture.push(b" last");
        assert!(capture.head.len() + capture.tail.len() <= HEAD_BYTES + TAIL_BYTES);
        let text = capture.text();
        assert!(text.starts_with("first ") && text.ends_with(" last") && text.contains("were not kept"));
    }

    #[test]
    fn only_known_variables_reach_a_command() {
        let current =
            [("PATH", "/bin"), ("OPENAI_API_KEY", "k"), ("CONTROL_PLANE_API_KEY", "k"), ("Path", "x"), ("LC_ALL", "C"), ("MY_FLAG", "1")]
                .map(|(a, b)| (OsString::from(a), OsString::from(b)));
        let names = |extra: &[String]| -> Vec<String> {
            environment(extra, current.clone().into_iter()).into_iter().map(|(n, _)| n.to_string_lossy().into_owned()).collect()
        };
        assert_eq!(names(&[]), ["PATH", "Path", "LC_ALL", "TERM", "NO_COLOR"]);
        assert!(names(&["my_flag".into()]).contains(&"MY_FLAG".to_string()));
    }

    #[test]
    fn inline_scripts_are_noticed() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(runs_inline_code("bash", &args(&["-lc", "x"])));
        assert!(runs_inline_code("/usr/bin/python3.12", &args(&["-c", "x"])));
        assert!(runs_inline_code("CMD.EXE", &args(&["/C", "dir"])));
        assert!(!runs_inline_code("git", &args(&["-c", "a=b", "status"])));
        assert!(!runs_inline_code("bash", &args(&["script.sh"])));
    }

    #[test]
    fn a_program_in_the_project_does_not_replace_a_real_one() {
        let dir = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(dir.path()).unwrap();
        let name = if cfg!(windows) { "whoami.exe" } else { "whoami" };
        std::fs::write(base.join(name), "fake").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(base.join(name), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let root = Root { name: "demo".into(), path: base.clone(), write: false, commands: true };
        let found = find_program("whoami", &base, &root).unwrap();
        assert!(!found.starts_with(&base), "{found:?}");
        assert_eq!(find_program(&format!("./{name}"), &base, &root).unwrap(), base.join(name));
        assert_eq!(find_program("../x", &base, &root).unwrap_err().code, ErrorCode::OutsideRoot);
    }
}
