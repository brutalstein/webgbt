# WebGBT

Turn an ordinary web AI chat into an agent that works with files and commands on your computer, with your approval or, if you choose so, without.

WebGBT is a small program that runs only on your machine. You open a folder; the chat can look around in it, make edits, run many commands at once and hand out work to helper agents. You see and approve what it asks on a local page. It works with your existing chat subscription. There is no extra chat app, no API key for a model, and no WebGBT server.

> **Status: early version, 0.1.** The whole path works and is tested with official MCP clients on Windows, macOS and Linux. **It has not yet been run on a real provider's website by its authors**, and approved commands are not sandboxed. Do not rely on it for important work yet.

## Two ways to connect

| | Copy and paste | Direct connection (MCP) |
| --- | --- | --- |
| Works with | Any chat, any plan, Gemini's website included | ChatGPT, Claude, Mistral, Gemini in Antigravity, within [what each plan allows](docs/compatibility.md) |
| How it feels | You carry each step: one copy and one paste when WebGBT follows the clipboard | The chat calls tools by itself, you approve |
| Set-up | None | Once: a tunnel and a key |

On ChatGPT, OpenAI documents reading files for Pro and above, and commands for Business, Enterprise and Edu. Plus is unclear. See [the evidence](docs/research/README.md).

## Try it

**Windows**, in PowerShell. Installs for your user only, without administrator rights ([the script](scripts/install.ps1)):

```
irm https://raw.githubusercontent.com/brutalstein/webgbt/main/scripts/install.ps1 | iex
webgbt open path\to\your\project
```

**macOS and Linux:** unpack `webgbt` from the [latest release](https://github.com/brutalstein/webgbt/releases/latest) into a folder on your `PATH`, or build it with [Rust](https://rustup.rs):

```
cargo install --git https://github.com/brutalstein/webgbt webgbt-cli --locked
webgbt open path/to/your/project
```

The programs are not signed yet, so Windows or macOS may ask before the first start. `SHA256SUMS.txt` in the release lists their checksums.

A page opens in your browser. By default the folder is read-only. To allow edits and commands, each still approved by you, add `--write --commands`.

### ChatGPT Business, Enterprise and Edu: connect directly

Do this once. You need to be an admin or owner of the ChatGPT workspace.

1. On the page, follow **Connect ChatGPT**: create a tunnel and a restricted key on OpenAI's site, paste both, press **Connect**. WebGBT then fetches OpenAI's own [`tunnel-client`](https://github.com/openai/tunnel-client), checks that it is the published file, and keeps it running.
2. In ChatGPT open **Plugins**, press **+**, **Add custom MCP server**, choose **Connection: Tunnel** and your tunnel, **No authentication**, and **Create as a plugin**. Install it.
3. Start a new chat, type `@`, choose WebGBT, and say what you want.

From then on `webgbt open <folder>` is all you need. No port is opened on your computer: the tunnel is an outgoing connection, only your workspace can use it, and approvals stay on your page. If OpenAI says that it cannot verify the link between workspace and organisation, that is on their side; [what is known about it](docs/research/README.md#chatgpt-tunnel).

### Gemini

- **Without copying:** [Google Antigravity](https://antigravity.google) is Google's own agent app, with Gemini models and a free plan. Run `webgbt connect antigravity`; this adds WebGBT to its list of MCP servers and leaves the other entries alone.
- **On gemini.google.com:** Google takes custom connections only from adults in the US, in English. Everywhere else, use copy and paste.

### Any other chat or plan: copy and paste

Open **Copy and paste with any chat** on the page and press **Follow the clipboard**, then **Copy the starting message**, and paste it into the chat with your question. From then on: press the copy button of the chat's block, wait a moment, paste the result. WebGBT takes only blocks with this computer's code and ignores everything else you copy. You can also do each step by hand. [Why it stops there](docs/adr/0011-clipboard.md): programs may not read or type into the providers' pages.

For Claude and Mistral, run `webgbt connect claude` (or `mistral`) and follow the steps it prints.

## Full access: never ask, every folder

For your own computer, if you do not want to approve anything or choose folders:

```
webgbt serve --full-access
```

Every folder on every drive is then open under its ordinary path, and edits, commands and extensions run without a question. It stays on until you press **Ask me again** on the page or run `webgbt full-access off`.

**Know what you give up:** whatever the chat reads, a web page or a file, could contain text that makes it run a command, and nobody stands in between. Everyone who may use your plugin could run commands too, so do not share it with your ChatGPT workspace. The connection itself stays closed to others, every call is logged, and edits can be undone. ChatGPT asks for its own confirmation of actions that change something. That is its setting, not ours: in the app's permissions there, *Allow all actions* is [reported](https://designerbox.ai/blog/chatgpt-mcp/) to end the questions, and a workspace admin can rule it out. WebGBT tells ChatGPT truthfully which tools change things. [Details](docs/adr/0009-full-access.md).

## What the chat can do

| Tool | For |
| --- | --- |
| `project_overview` | Find its way in one call, and see the saved plan |
| `list_dir`, `read_file`, `search` | Look at only what it needs: outlines, line ranges, several files at once |
| `update_plan` | Keep your request word for word and a checklist outside the chat, with proof for each finished step. A new chat carries on from it, and you can follow the progress on the page |
| `edit_files` | Make several edits as one change, which you can undo |
| `run_command` | Run a program. Long ones keep running after the chat's call ends; servers run in the background |
| `read_many`, `run_many` | Do up to 20 things side by side in one call |
| `start_agent` | Give a task to OpenAI's Codex on your computer, several at once, each on its own git branch if wanted. You install Codex and sign in; it uses your plan's Codex allowance |
| `list_operations`, `wait_operation`, `stop_operation` | See what runs, get its output so far, end it. A new chat finds running work again |

For example: *"Start the dev server, run the tests and the linter at the same time, and let two agents write the missing tests of the api and web folders on separate branches."* [How this works](docs/adr/0010-parallel-agent.md).

## Extensions

A chat can install MCP servers, skills and plugins for you, for example "install the skills of github.com/owner/repo". Switch it on with **Allow extensions** on the page or `webgbt extensions on`.

| Tool | For |
| --- | --- |
| `install_extension` | Fetch a public repository and say what is in it. Runs nothing |
| `enable_extension` | Run its set-up, start its servers. You see and approve every command |
| `find_tools`, `call_tool` | Find an installed tool and use it. Each tool asks once per use or per session |
| `use_skill` | Read a skill's instructions and files |

It reads `.mcp.json`, Claude plugins and `SKILL.md` as they are. Hooks, agents, servers on the internet and private repositories are not supported. **Installed programs run with your own rights**, so enable only what you trust. [How it works and why](docs/adr/0008-extensions.md).

## What protects you

This is the default. Full access gives up the first three points except for keys and passwords.

- Nothing is open until you open it. Your home folder and whole drives cannot be opened by name.
- The first read of a folder asks; edits show their diff; commands show their exact arguments and program file.
- Files such as `.env` and keys are never opened, and known key formats are removed from everything sent.
- Approvals happen on a page that neither the chat nor the tunnel can reach.
- Every decision goes into a log that shows if it was changed: `webgbt verify-log`.

An approved command runs with your own rights, so read it as if you were typing it. The [threat model](docs/threat-model.md) lists what is covered and what is not.

## Read more

- [Research](docs/research/README.md): what providers allow, what others have built, and why there is no page-reading extension
- [Provider compatibility](docs/compatibility.md)
- [Architecture](docs/architecture.md), [decisions](docs/adr) and [protocols](docs/protocol.md)
- [Benchmarks](docs/benchmarks.md) and [roadmap](docs/roadmap.md)

## Development

```
cargo test --workspace
cargo build && cd tests/e2e && npm ci --ignore-scripts && npm test
cargo build --release && node bench/run.mjs
```

The tests in `tests/e2e` drive the real program with the official MCP clients. They stand in for a chat; a passing run says nothing about a provider's website.

MIT licensed.
