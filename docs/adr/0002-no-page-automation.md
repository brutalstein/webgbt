# ADR 2: No automated page driving; the fallback is moved by a person

**Status:** accepted, 2026-12-30

**Context.** Some chats and plans have no MCP support. An extension could watch the page, run requests and send results by itself. OpenAI, Anthropic, Grok and DeepSeek terms restrict automated reading or non-human access, and page adapters break often.

**Decision.** The fallback is the **relay**: the model writes a small text block, the person pastes it into the local console, reviews it, approves it, and pastes the result back. A future extension may shorten this, but only on a click, only on text the person selected, and never pressing Send.

**Consequences.** The relay works today on any plan of any chat, and the final paste is a second moment of consent before data leaves. The cost is effort: two pastes for each step, so it suits short tasks and trying things out.

**Rejected.** Full automation as in MCP-SuperAssistant; reading responses from the network; private endpoints.
