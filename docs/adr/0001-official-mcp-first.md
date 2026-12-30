# ADR 1: Provider-supported MCP is the primary lane

**Status:** accepted, 2026-12-30

**Context.** The project idea assumed a browser extension at the centre. Research shows that ChatGPT, Claude, Gemini, Grok, Mistral and Perplexity now document custom MCP servers for ordinary chats ([research](../research/README.md)).

**Decision.** The primary lane is a standard MCP server over HTTP and stdio, using the official Rust SDK. For ChatGPT we rely on OpenAI's own Secure MCP Tunnel.

**Consequences.** No page scraping and no private APIs. The provider sees and logs each call, and its plan limits apply: a provider can refuse writes, and WebGBT will not disguise a tool to get round that. The local server must understand both the stateless 2026-07-28 protocol and older versions.

**Rejected.** Our own hosted relay service: it would put user data on infrastructure the project runs, against "no mandatory cloud".
