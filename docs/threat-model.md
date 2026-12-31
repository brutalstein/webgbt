# Threat model

## What we protect

Files outside granted folders; secrets inside them; the integrity of files; the ability to run programs; the user's decision itself.

## Who we do not trust

The model's output, the text it reads (web pages, repository files, command output), web pages open in the user's browser, anyone on the internet who finds a tunnel address, and other devices on the network.

We do trust: the operating system, the user's own account, and the provider with data the user agrees to send. **Another program already running as the user is out of scope**: it can read the same files without us.

## Threats and answers

| # | Threat | Answer | Test |
| --- | --- | --- | --- |
| T1 | Injected text makes the model read other files | Only granted folders exist; first read per folder asks | `security.rs` |
| T2 | `../`, absolute paths, symlinks, junctions | Handle-based access (ADR 5) | `security.rs` |
| T3 | Secrets inside a granted folder | Names such as `.env`, `*.pem`, `.ssh/` always refused; known key formats removed from all output | `security.rs` |
| T4 | Injected text makes the model run a command | Commands off by default, each one approved with its full argument list and resolved path; no shell is added | `security.rs` |
| T5 | Misleading approval text (hidden characters, right-to-left marks) | Control and direction characters are shown as visible codes | `display.rs`, `security.rs`, `page.test.mjs` |
| T6 | The file changes between approval and edit | Hash checked again at write; replaced by rename; undo refuses to overwrite later work | `security.rs` |
| T7 | A website calls the local ports (CSRF, DNS rebinding) | Host and Origin checks, keys in headers rather than cookies | `gate.test.mjs` |
| T8 | Someone finds the tunnel address | A 256-bit key is needed; only the MCP port may be tunnelled; approvals are on the other port | `gate.test.mjs` |
| T15 | The tunnel program is replaced on its way here | Fixed version, SHA-256 in our source, refused on any difference; the user's own installation is used where there is one | `tunnel.rs` |
| T16 | The OpenAI key leaks | It may only use tunnels; private file; passed in the environment, never on a command line; removed on disconnect | `tunnel.test.mjs` |
| T17 | A repository runs code while it is fetched | https only; hooks, links, submodules, credential helpers and file filters of large files off; nothing in it is started | `fetch.rs`, `extensions.rs` |
| T18 | An installed tool changes after it was approved | The approval is bound to a hash of its definition | `extensions.rs` |
| T19 | A skill's file path leads out of its folder | Same handle-based rules as opened folders | `extensions.rs` |
| T20 | Injected text makes the chat install something | Off by default; fetching and enabling each show the address or commands and ask; never granted for a session | `extensions.rs` |
| T9 | A connection approves its own request | Connection keys are refused by the console, the console secret is only in memory | `gate.test.mjs` |
| T10 | Keys leak through the environment of a command | Environment rebuilt from a short allowlist | `security.rs` |
| T11 | A retry runs a command twice | ADR 6 | `engine.rs` |
| T12 | Runaway output or processes | Byte caps, timeouts, process-tree kill, concurrency limits | `security.rs` |
| T13 | Later denial of what happened | Hash-chained log, `webgbt audit verify` | `audit.rs` |
| T14 | A program placed in the project folder shadows a real one (Windows searches the current folder) | Programs are resolved from `PATH` first and started by full path | `command.rs` |

| T21 | Another program or page puts a request on the clipboard | Off by default; every request must carry a random code from the starting message; other text is neither parsed, kept nor logged | `clipboard.rs`, `gemini.test.mjs` |
| T22 | A batch hides what it does | Each call inside is judged, approved and logged by itself; a batch of reads refuses anything that writes | `engine.rs` |

## Full access

`full_access` ([ADR 9](adr/0009-full-access.md)) is for one person on their own computer. It removes the answers to **T1, T2, T4, T17 to T20**: every folder is open and nothing asks. Injected text can then make the chat run any program with the user's rights, and WebGBT cannot tell such a request from a wanted one. The same holds for everyone who may use the plugin, if it is shared with a workspace.

Still in force, and tested in `full_access.rs` and `agent.test.mjs`: keys for every connection, Host and Origin checks, separate ports (T7, T8, T9), file tools that refuse secret-named files and WebGBT's own folder, redaction (T3), the scrubbed environment (T10), limits (T12), and the log (T13). A command can read what the file tools refuse, so these protect against accidents, not against an attack.

## Known gaps

- **Edits plus tests is code execution.** When both are allowed for a session, the chat can write code and have the test command run it. Do this only in projects where you would run the chat's code anyway.
- **"Allow every command in this folder" removes the last check.** It is offered on the card of a command, holds until WebGBT stops, and covers one connection and one folder. Injected text could then run programs. Files outside the folder are in reach of any program.
- **Everyone who may use the plugin in the ChatGPT workspace can send requests.** They wait for approval on this computer, but a session permission does not tell people apart. Do not share the plugin with the workspace.
- **The plan is a memory, and a memory can be poisoned.** Text in a file could talk a chat into saving a misleading note, which the next chat reads. The plan is shown on the console for that reason.
- The results of finished operations are kept in memory and are lost when WebGBT stops.
- **Extensions are code and instructions of strangers.** Enabled servers run with the user's rights, and `npx`-style servers can fetch different code at each start. A skill can tell the chat to do harmful things; those still need approval.
- **Helper agents decide for themselves.** `start_agent` is approved once for a whole task; Codex then runs its own commands, in its `workspace-write` sandbox, or with full access in none.
- **No sandbox.** An approved command has all of the user's rights, including the network and files outside the folder. Approve commands as you would type them.
- **Redaction is pattern matching.** It misses secrets in unknown formats. It is a second line, not a promise.
- **The log shows tampering, not deletion of its end.** Someone with write access can cut off the newest entries.
- On Unix a process that starts its own session can outlive the process-group kill.
- A hard link to a sensitive file is not recognised by name.
- Data sent to a provider is under that provider's retention and training settings.
