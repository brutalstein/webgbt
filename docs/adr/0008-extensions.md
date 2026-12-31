# ADR 8: Extensions behind five fixed tools

**Status:** accepted, 2026-12-31

**Context.** Users want to add MCP servers, skills and plugins, for example from a repository. A chat pays context for every tool it sees, providers cache or review tool lists, and what is installed is code from strangers.

**Decision.**

- A chat gets five fixed tools: `find_tools`, `call_tool`, `use_skill`, `install_extension` and `enable_extension`. Definitions of installed tools are looked up when needed.
- They are off until the user switches them on.
- Fetching and running are two steps with two approvals. `install_extension` clones over https with hooks, links, submodules, credentials and other protocols switched off, records the commit, and runs nothing. `enable_extension` shows every command, the variables that are passed on, and the skills, and only then runs them.
- Each installed tool asks separately. A permission for the session holds for one tool with exactly the definition the user saw. If the server describes the tool differently later, nothing is called until the user enables it again.
- `call_tool` is always announced to the provider as a tool that may change things, whatever the inner tool says about itself.
- Secrets are named, never given: a server gets the variables that the user set in WebGBT's own environment.
- We read the common formats as they are: `.mcp.json`, `mcp.json`, `.claude-plugin/plugin.json`, `SKILL.md` and a plugin's `commands/`.

**Not supported.** Hooks and agents of plugins (a web chat cannot run them), servers on the internet (they belong in the chat itself), private repositories, pictures in results, automatic updates.

**Consequences.** Enabled programs are not sandboxed and run with the user's rights. That is the largest risk in WebGBT and the reason for the default. A provider sees `call_tool` with the inner name as an argument, so its own per-tool settings do not reach the inner tools.

**Rejected.** Adding each installed tool to the provider's tool list: costs context in every chat and needs a refresh in the provider's settings after each change. An own package format or store: the existing formats are enough.
