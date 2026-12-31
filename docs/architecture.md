# Architecture

WebGBT is one local daemon. Every way a chat can reach it (a *lane*) ends in the same engine, so permissions, approvals, limits and logging cannot differ between lanes.

```
 ChatGPT ── OpenAI tunnel ── tunnel-client ─────── /mcp ────┐
 Claude, Mistral ── HTTPS tunnel ───────────── /mcp ────────┤   gateway (lanes)
 any chat ── you, copy and paste ── console ── relay ───────┘
                                                            │
                                       ┌────────────────────▼────────────────────┐
                                       │ engine                                  │
                                       │  registry → plan → policy → approval    │
                                       │  → run (limits, cancel) → redact → budget│
                                       │  → audit                                │
                                       └────────────────────┬────────────────────┘
                                                            │ Tool trait
                                        files (cap-std) · search · edit · commands
```

## Modules

| Brief | Where | State in 0.1 |
| --- | --- | --- |
| Core runtime, orchestration | `webgbt-core::engine` | Working: lifecycle, cancellation, timeouts, concurrency limits, duplicate prevention, detached operations |
| Capability registry | `webgbt-core::registry` | Working: tools appear only when a folder allows them; per-tool version |
| Security engine | `webgbt-core::{policy,redact,audit,display}` | Working: grants, approvals, secret rules, hash-chained log. No OS sandbox yet |
| Context engine | `webgbt-core::budget`, `webgbt-tools::{overview,outline,plan}` | Working: project overview, outlines, line ranges, byte budgets, resumable output, a plan that outlives the chat. No semantic index yet |
| Filesystem engine | `webgbt-tools::{read,search,edit}` | Working: list, read, search, grouped edits, undo. No persistent index yet |
| Execution engine | `webgbt-tools::command` | Working: direct program start, scrubbed environment, process-tree kill |
| Transport layer | `webgbt-gateway` | Working: MCP over HTTP, MCP over stdio, relay |
| Provider adapter SDK | `providers/*.json` | Working for the official and relay lanes: adding a provider is a data file |
| Plugin SDK | `webgbt-extensions`, `webgbt_core::tool::Tool` | Working: MCP servers, skills and plugins from a repository ([ADR 8](adr/0008-extensions.md)). Built-in tools implement one trait |
| Browser integration | none | Deliberately not in 0.1, see [ADR 2](adr/0002-no-page-automation.md) |

Dependencies point one way: `cli → gateway → extensions → tools → core → protocol`. The core knows no provider, no HTTP and no MCP type.

## Life of a call

1. **Plan.** The tool checks the arguments and produces a `Plan`: the capability needed, a plain-language summary, a preview (a diff, or the exact argument list) and a fingerprint. Planning has no side effects.
2. **Policy.** `Allow`, `Ask` or `Deny` for this connection and capability.
3. **Approval.** Shown on the local console. The plan is frozen: what was shown is what runs, and edits re-check the file's hash first.
4. **Run.** Under a concurrency limit, a timeout and a cancellation token.
5. **Return.** Secret patterns are removed, output is cut to the budget with a note on how to get the rest, and the outcome is logged.

A call that outlives the inline wait (40 s by default, below the 60 s after which ChatGPT was seen to repeat calls and the 120 s OpenAI tunnel deadline) returns an `operation_id`. The model collects the result with `wait_operation`.

## Two listeners

| Listener | Default | Who may reach it |
| --- | --- | --- |
| Console | `127.0.0.1:7420` | Only a browser on this computer, with a session opened by a one-time code |
| MCP | `127.0.0.1:7421` | Connections with a key. This is the only port a tunnel may point at |

They are separate sockets so that a tunnel can never expose approvals.
