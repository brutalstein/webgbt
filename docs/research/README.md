# Research: how can an ordinary web chat use a local computer?

Researched 2026-12-30. Provider rules change often; every claim below carries its source and the date the source was read. Machine-readable per-provider data lives in [`/providers`](../../providers), and the table in [compatibility.md](../compatibility.md) is generated from it.

## The question that decides the design

Which mechanisms let a normal web conversation *ask* for a local action and *get the result back*, for which providers and plans, and under which terms?

There are only four candidates.

| # | Mechanism | Who carries the request | Verdict |
| --- | --- | --- | --- |
| A | **Provider-supported custom MCP server** | The provider's own servers call a tool endpoint the user registered | **Primary lane.** Documented and supported by the provider |
| B | **User-mediated relay**: the model writes a request as text, the person moves it to WebGBT and moves the result back | The person | **Universal fallback.** Works wherever a person can copy and paste |
| C | Browser extension that watches the page, runs requests and submits results by itself | A script reading and driving the provider's page | **Rejected** (see below) |
| D | Private provider endpoints or extracted session tokens | A script | **Rejected.** Ruled out by the project brief and by every provider's terms |

### Finding 1: the official lane now exists in ordinary chat

This is the biggest change against the assumption that a browser extension must be the centre of the product.

- **ChatGPT** web can add a custom MCP server from the Plugins page. The connection is either a public HTTPS URL or a [Secure MCP Tunnel](https://developers.openai.com/api/docs/guides/secure-mcp-tunnels), whose [open-source client](https://github.com/openai/tunnel-client) (Apache-2.0) runs next to a local server and only makes outbound connections. Tools without `readOnlyHint` are treated as writes, and writes ask for confirmation by default ([developer docs](https://developers.openai.com/api/docs/guides/developer-mode), read 2026-12-30).
- **Claude** supports custom connectors on Free (one connector), Pro, Max, Ultra, Team and Enterprise. The server must be reachable from Anthropic's cloud on port 443; an API key in a header, OAuth and no sign-in are all supported ([help article](https://support.claude.com/en/articles/11175166-get-started-with-custom-connectors-using-remote-mcp.md)).
- **Gemini** accepts custom MCP servers for personal accounts, but only for adults **in the US, in English, with History on** ([help article](https://support.google.com/gemini/answer/17209137)).
- **Grok** offers custom connectors and documents tunnelling a local server ([connectors](https://docs.grok.com/grok/connectors), [tunnelling](https://docs.grok.com/grok/connectors/custom-mcp-tunneling)).
- **Mistral** and **Perplexity** accept custom remote MCP servers too ([Mistral](https://docs.mistral.ai/le-chat/knowledge-integrations/connectors/mcp-connectors), [Perplexity](https://www.perplexity.ai/help-center/en/articles/13915507-adding-custom-remote-connectors)).
- **DeepSeek** web chat: we found no documented custom connector. Absence of evidence, not proof of absence.

### Finding 2: on ChatGPT, the plan decides what is possible, and OpenAI's own pages disagree

| Source | What it says |
| --- | --- |
| [Help article 12584461](https://help.openai.com/en/articles/12584461-connecting-custom-mcp-servers-in-chatgpt) | "Full MCP is only available to Business and Enterprise/Edu users, currently." "Pro users can connect custom MCP servers with read/fetch permissions." Plus, Go and Free are not mentioned. Web only |
| [Pricing page](https://chatgpt.com/pricing) (copy of 2026-12-15) | Plus and Pro include "Developer mode (beta)". Free and Go do not list it |
| [OpenAI staff post, 2026-10-01](https://community.openai.com/t/developer-mode-missing-from-security-login-on-chatgpt-pro/1402157) | Developer mode is no longer needed; "all eligible users can now connect custom MCP servers" |
| [Third-party project WebAI2PC](https://github.com/Latticect/WebAI2PC/blob/main/COMPATIBILITY.md) | Reports read, write and command tools working in ordinary Chat on paid accounts. Not verified by us |

So: **reading a local file from ordinary ChatGPT Chat is documented on Pro and above. Running a command is documented only on Business, Enterprise and Edu.** On Plus it may work; only a test on a real account can tell.

Some tools could be made to "work" on read-only plans by labelling a command tool as read-only. WebGBT never does this. Annotations are the provider's and the user's safety signal, and lying in them would bypass a plan restriction. A test enforces it.

#### ChatGPT tunnel

- On **Business** only admins and owners can create an MCP plugin. The person also needs *Tunnels: Read + Manage* (to create the tunnel) and *Read + Use* (to run it) in the OpenAI Platform organisation ([help](https://help.openai.com/en/articles/12584461-connecting-custom-mcp-servers-in-chatgpt), [tunnel guide](https://developers.openai.com/api/docs/guides/secure-mcp-tunnels)).
- The tunnel must be linked to the ChatGPT **workspace ID**, or ChatGPT does not list it. Workspace settings, General shows that ID ([help, written for Enterprise](https://help.openai.com/en/articles/8411955-managing-workspace-settings-in-chatgpt)).
- Between June and August 2026 Business users reported that this link could not be made (`tunnel_principal_association_unverified`). OpenAI said on 2026-08-05 that a fix was rolled out: sign in with one account that manages tunnels in the organisation **and** administers the workspace, then create or update the tunnel again ([forum](https://community.openai.com/t/unable-to-create-secure-mcp-tunnel-tenant-context-missing-fallback-missing-entry/1382009?page=2)). We have not seen it confirmed for every account. Only OpenAI's support can help when it still fails.
- A new tunnel needs about 30 seconds, and a new role up to 30 minutes, before it works ([client docs](https://github.com/openai/tunnel-client/blob/master/docs/permissions.md)).

### Finding 3: an automatic page-driving extension conflicts with provider terms

| Provider | Relevant term |
| --- | --- |
| OpenAI | Prohibits "Automatically or programmatically extracting data or Output" and "circumventing any rate limits or restrictions" ([terms](https://openai.com/policies/eu-terms-of-use/), updated 2026-01-16; we could read the Europe version only) |
| Anthropic | Prohibits access "through automated or non-human means, whether through a bot, script, or otherwise" except with an API key or explicit permission ([consumer terms](https://www.anthropic.com/legal/consumer-terms), effective 2025-10-08) |
| Grok (SpaceXSI) | Prohibits "unauthorized automated or non-human means, whether through a bot, script, or otherwise" ([acceptable use](https://spacexsi.com/legal/acceptable-use-policy)) |
| Google | Prohibits automated access "in violation of the machine-readable instructions" on its pages, such as robots.txt ([terms](https://policies.google.com/terms), effective 2026-07-30) |
| DeepSeek | Prohibits capturing content with "robots, spiders or other automatic setups" ([terms](https://cdn.deepseek.com/policies/en-US/deepseek-terms-of-use.html), 2026-03-27) |

A script that reads each answer out of the page and submits the next message is, on a plain reading, what these clauses describe. This is our reading, not legal advice, and no provider has confirmed it. The engineering case points the same way: the leading extension in this space carries about 21,700 lines of per-site adapter code that breaks when a page changes.

What stays open is an extension that acts **only on a person's click, on text that person selected**, and never presses Send. That is a convenience over copy and paste, and it is on the roadmap as such.

### Finding 4: this field is busy

| Project (commit read) | Lane | Strengths | Limits that matter here |
| --- | --- | --- | --- |
| [MCP-SuperAssistant](https://github.com/srbhptl39/MCP-SuperAssistant) `66cf4b9`, MIT | C | 16 site adapters, polished UI, automation off by default | DOM automation (auto-insert, auto-submit, auto-run); defaults to a plain localhost proxy; high upkeep |
| [WebAI2PC](https://github.com/Latticect/WebAI2PC) `7d705ab`, MIT | A | OAuth 2.1, Studio UI, Office files, undo, three OSes, live-tested on Gemini and ChatGPT | Default tier can write and execute with confirmation prompts disabled, per its own security notes; Python runtime; includes a bridge for workspaces that block external servers |
| [chatgpt-local-coder](https://github.com/hoanganhduc/chatgpt-local-coder) `82b01ec`, MIT | A | OpenAI tunnel support, 53 tools, honest annotations | Commands run with full host privileges; large tool list costs context; Node runtime |
| [Local-Private-MCP-Workbench](https://github.com/1peeweehendrix-sketch/Local-Private-MCP-Workbench) `12be7c6`, MIT | A | Task-scoped permissions, review UI, checkpoints | ChatGPT-centred, large surface |
| [CmdJet](https://github.com/luckysolanki902/cmdjet) `dea81cb`, MIT | A | Rust, under 700 KB, compact output | Command runner first, allowlist model |
| [LLMBridge](https://github.com/BOT-HARI-01/LLMBridge) `e1c2ebb`, MIT | A | Editor approvals, secret rules, undo. Started as a Native Messaging extension and **moved to MCP** | Needs VS Code; token may travel in the URL |
| [Desktop Commander](https://github.com/wonderwhy-er/DesktopCommanderMCP) `f293ae3`, MIT | A | Mature, widely used | States plainly that directory limits are guardrails which commands and symlinks can bypass |

**What is left for WebGBT to be?** Not "the first" and not "the one with most tools". The gaps we found, and aim at:

1. **Approval outside the model and outside the provider.** Most projects we read rely on provider prompts, tiers or allowlists. LLMBridge comes closest, with editor dialogs for destructive actions, but needs VS Code. WebGBT makes a local approval the default for every kind of access, on a page neither the model nor the provider can reach.
2. **One policy engine behind every lane**, so a chat with no MCP support gets the same rules, preview and audit trail as one with it.
3. **A lane that works on every plan today**, including free ones, without automating anybody's website.
4. **Handle-based file access** instead of path-string checks, so symlink tricks fail in the operating system layer.

### Finding 5: a normal chat can work like an agent, within limits it does not control

With tools connected, a ChatGPT conversation already calls several tools in one turn. What gets in the way is documented only in part; the rest comes from users' measurements, so treat these as observations and not as rules:

| Limit | Evidence | What WebGBT does |
| --- | --- | --- |
| The web client seems to give up on a call after about 60 s and sends it again | [Server log of 187,000 calls](https://community.openai.com/t/web-client-connection-interrupted-with-a-custom-mcp-connector-server-side-evidence-from-187k-tool-calls-follow-up-to-the-closed-topic-1388400/1405722), Sep to Oct 2026 | Answers within 40 s, keeps the work running, never runs a repeat twice |
| Turns with tools often stop after 23 to 26 minutes, though some ran past 100; support mentioned a ceiling of 64 calls | [User reports](https://community.openai.com/t/chatgpt-web-tool-enabled-turns-regress-to-25-26-min-since-aug-20-work-lacks-custom-mcp/1397358), Aug to Oct 2026 | Several files in one read, several edits in one change, one overview call; the plan lets the next turn continue |
| Context is finite, and long chats lose their beginning | General property of these models | Byte budgets, outlines, and the user's request saved word for word outside the chat |
| Thinking models draw on an allowance shared with Codex; plain text on Instant does not | [Help article](https://help.openai.com/en/articles/20001625-understanding-chatgpt-and-codex-shared-usage-limits), Dec 2026 | Nothing: WebGBT is **not** a way round usage limits |

What no local tool can promise: that the model does everything asked, that it notices its own mistakes, or that a turn runs until the work is done. The saved plan makes gaps visible and asks for proof; it does not make them impossible.

### Finding 6: Gemini, outside the US

Read on 2026-12-31. Google's [help page](https://support.google.com/gemini/answer/17209137) opens custom connections on gemini.google.com only to adults with personal accounts in the US, in English. [Antigravity](https://antigravity.google/docs/faq), Google's agent app, is available in many more countries, Türkiye among them, also on the free plan, and [documents](https://antigravity.google/docs/mcp) local MCP servers. The older Gemini CLI no longer serves personal accounts.

Whether another program may start Antigravity's command line is an open question that [users have asked](https://discuss.ai.google.dev/t/is-invoking-the-official-antigravity-cli-agy-print-from-a-third-party-developer-tool-an-acceptable-use/175462) and Google has not answered, so WebGBT does not do it.

### Finding 7: helper agents on a ChatGPT plan

OpenAI documents a [non-interactive mode](https://developers.openai.com/codex/noninteractive) of its Codex CLI, which reuses the user's own sign-in. That makes it the official way to run several agents side by side from a script. They draw on the plan's Codex allowance.

## Reuse decisions

| Need | Chosen | Why |
| --- | --- | --- |
| MCP protocol | [`rmcp`](https://github.com/modelcontextprotocol/rust-sdk), the official Rust SDK | Speaks both the stateless [2026-07-28 revision](https://modelcontextprotocol.io/specification/2026-07-28/changelog) and earlier handshake-based ones |
| ChatGPT tunnel | OpenAI `tunnel-client`, run by the user | Official, outbound only, Windows, macOS and Linux |
| File confinement | [`cap-std`](https://github.com/bytecodealliance/cap-std) | Directory handles; the OS refuses escapes |
| Tree walking | `ignore` (from ripgrep) | Respects `.gitignore` |
| Process trees | `process-wrap` | Job Objects on Windows, process groups on Unix |

### The author's related projects

- **[Agent-Execution-Runtime](https://github.com/brutalstein/Agent-Execution-Runtime)** `e756115`, MIT. The closest fit for the execution engine. Not embedded yet, for three reasons seen in its source: it needs Rust 1.101, commands start from a cleared environment, and approved programs are stored as canonical paths, which changes the name that multi-call launchers such as rustup's `cargo` see. The `Tool` trait leaves a clean place for it.
- **[Codaris](https://github.com/brutalstein/codaris)** `cc4c27d`, MIT. A local code index with an MCP server. A natural first *upstream* plugin once WebGBT can forward to other MCP servers.
- **[SealMux](https://github.com/brutalstein/sealmux)** `80e7e1c`, Apache-2.0. Credential broker. Relevant when tools need secrets; nothing in the first version does.

## What we could not verify

- Anything on a signed-in provider account. No provider conversation has been run by the authors yet.
- The OpenAI terms for users outside Europe (the page refused our fetch).
- Which confirmation a given ChatGPT plan shows for write tools. A [third party](https://designerbox.ai/blog/chatgpt-mcp/) who read OpenAI's help page in October 2026 lists four levels for each app, from *Always ask* to *Allow all actions*; that page refused our fetch.
- Whether Grok and Perplexity accept a static key on every plan.
