# Provider compatibility

Generated from [`/providers`](../providers) by `scripts/gen_compatibility.py`. Do not edit by hand.

**Documented** means that the provider's own pages describe it. It does not mean that we ran it. Real runs are listed separately below.

| Chat | Official MCP | Plans, as documented | Limits | WebGBT over MCP | Relay (copy and paste) | Read on |
| --- | --- | --- | --- | --- | --- | --- |
| [ChatGPT](https://chatgpt.com) | documented | **Free, Go:** Not listed<br>**Plus:** Unclear: pricing page lists developer mode (beta), help article does not mention Plus<br>**Pro:** Read-only tools<br>**Business, Enterprise, Edu:** Read and write tools | Set up on the web only<br>Tunnel deadline 120 s and 10 MiB per message<br>Needs an OpenAI Platform organisation linked to the ChatGPT workspace, a tunnel and a restricted key<br>On Business, only workspace admins and owners can add it | supported | works-anywhere | 2026-12-30 |
| [Claude](https://claude.ai) | documented | **Free:** One custom connector<br>**Pro, Max, Ultra:** Yes<br>**Team, Enterprise:** Added by an Owner | Server must be reachable from the internet on port 443 | supported | works-anywhere | 2026-12-30 |
| [Gemini](https://gemini.google.com) | documented | **Personal accounts:** Adults in the US, English only, History on<br>**Work and school accounts:** Not supported | Manual confirmation before writes | not possible outside the US; there it needs the OAuth server (roadmap phase 2) | works-anywhere | 2026-12-31 |
| [Gemini in Antigravity](https://antigravity.google) | documented | **Personal Google accounts:** Adults in Google's supported countries, also on the free plan | A desktop app and a terminal program, not a website<br>Asks before each tool until the user allows webgbt/* in its permissions | supported | not-needed | 2026-12-31 |
| [Grok](https://grok.com) | documented | **All users:** Connectors available<br>**Business, Enterprise:** An admin provisions them first | Localhost and private addresses are rejected | planned: needs the OAuth server (roadmap phase 2) | works-anywhere | 2026-12-30 |
| [Mistral](https://chat.mistral.ai) | documented | **Free, Pro, Max:** The account owner is the administrator<br>**Team, Enterprise:** Added by an administrator | No dynamic tool discovery | supported | works-anywhere | 2026-12-30 |
| [Perplexity](https://www.perplexity.ai) | documented | **Pro, Max:** Reported by a third party; the help article does not list tiers<br>**Organisations:** Off until an admin allows it | HTTPS only | untested: should accept the same key as Claude | works-anywhere | 2026-12-30 |
| [DeepSeek](https://chat.deepseek.com) | not-found | - | No documented custom connector found for the web chat | not possible today | works-anywhere | 2026-12-30 |
| Any other chat | depends | - | Any client that speaks MCP over HTTPS with a key, or over stdio, can connect | supported | works-anywhere | 2026-12-30 |

## Runs on a real provider

**None yet.** Everything tested so far used local MCP clients, not a provider's website.

## Sources

- **ChatGPT:** <https://help.openai.com/en/articles/12584461-connecting-custom-mcp-servers-in-chatgpt>, <https://developers.openai.com/api/docs/guides/developer-mode>, <https://developers.openai.com/api/docs/guides/secure-mcp-tunnels>, <https://chatgpt.com/pricing>
- **Claude:** <https://support.claude.com/en/articles/11175166-get-started-with-custom-connectors-using-remote-mcp.md>
- **Gemini:** <https://support.google.com/gemini/answer/17209137>
- **Gemini in Antigravity:** <https://antigravity.google/docs/mcp>, <https://antigravity.google/docs/permissions>, <https://antigravity.google/docs/faq>
- **Grok:** <https://docs.grok.com/grok/connectors>, <https://docs.grok.com/grok/connectors/custom-mcp-tunneling>
- **Mistral:** <https://docs.mistral.ai/le-chat/knowledge-integrations/connectors/mcp-connectors>
- **Perplexity:** <https://www.perplexity.ai/help-center/en/articles/13915507-adding-custom-remote-connectors>
- **DeepSeek:** <https://cdn.deepseek.com/policies/en-US/deepseek-terms-of-use.html>
