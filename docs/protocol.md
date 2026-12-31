# Protocols

Version 1. Changes that break a reader raise the number; new optional fields do not.

## MCP lanes

Standard [Model Context Protocol](https://modelcontextprotocol.io/specification/2026-07-28). Served through the official Rust SDK, which accepts the stateless 2026-07-28 revision and earlier handshake-based versions.

- `POST /mcp` with `Authorization: Bearer <key>` or `X-WebGBT-Key: <key>`.
- `webgbt stdio --connection <name>` for local clients.
- The ChatGPT tunnel uses the HTTP port: WebGBT starts OpenAI's `tunnel-client run` and has it add the key as `X-WebGBT-Key`, which wins over an `Authorization` header that a chat may send along.
- Only the tools a connection can currently use are listed.
- `readOnlyHint` is true only for tools that change nothing.

### Tools

| Tool | Arguments | Read-only |
| --- | --- | --- |
| `project_overview` | `path` | yes |
| `list_dir` | `path?`, `depth?` | yes |
| `read_file` | `path`, `start_line?`, `max_lines?`, `outline?`, `also?` | yes |
| `search` | `query`, `path`, `regex?`, `glob?`, `max_results?` | yes |
| `update_plan` | `folder`, `goal?`, `request?`, `add?`, `set?`, `note?`, `replace?` | no: it writes WebGBT's own records |
| `edit_files` | `edits`: list of `path`, `old_text`, `new_text` (empty `old_text` creates a file) | no |
| `run_command` | `cwd`, `program`, `args?`, `timeout_seconds?` | no |
| `wait_operation` | `operation_id`, `from_line?` | yes |
| `find_tools` ¹ | `query?` | yes |
| `use_skill` ¹ | `skill`, `file?` | yes |
| `call_tool` ¹ | `tool`: `extension/server/tool`, `arguments?` | no |
| `install_extension` ¹ | `source`, `folder?`, `name?` | no |
| `enable_extension` ¹ | `name`, `setup?`: list of `program`, `args?`; `servers?`: list of `name?`, `program`, `args?`, `env?` (names only) | no |

¹ Only when the user switched extensions on ([ADR 8](adr/0008-extensions.md)).

Paths start with the folder's name: `demo/src/main.rs`.

### Result

Text for the model, plus a structured part:

```json
{ "v": 1, "status": "ok", "operation_id": "op_…", "truncated": false, "redactions": 0 }
```

`status` is one of `ok`, `error`, `awaiting_approval`, `running`, `denied`, `cancelled`, `expired`. For `awaiting_approval` and `running`, call `wait_operation`; do not repeat the original call.

`error` carries a stable `code`: `invalid_arguments`, `unknown_tool`, `not_found`, `outside_root`, `sensitive_path`, `not_permitted`, `conflict`, `too_large`, `timeout`, `busy`, `paused`, `failed`.

## Relay

The model writes one fenced block and stops:

````
```webgbt
{"v":1,"id":"1","tool":"read_file","args":{"path":"demo/notes.txt"}}
```
````

- `v` must be 1. `id` is any short string and is echoed back. Several blocks in one message are handled in order.
- The person pastes the message into the console. Every relay request that opens a file or runs something needs approval there, whatever other grants exist.

The console returns text to paste back:

````
```webgbt-result
{"v":1,"id":"1","status":"ok"}
```
<result text>
````

A block with the same `id` and content as an earlier one is answered with the earlier result, unless the person asks to run it again.

## Console API

Private to the bundled page and the CLI. Loopback only. Not a public interface, and it may change in any release.
