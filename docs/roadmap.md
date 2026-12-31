# Roadmap

Each phase ends with evidence, not with a feature list. A phase is done when its exit test has been run and its result is in the repository.

| Phase | Content | Exit test |
| --- | --- | --- |
| **0. Research** ✅ | Providers, terms, competitors, architecture | This folder |
| **1. Prove the mechanism** (current) | Engine, file and command tools, saved plan, MCP over HTTP and stdio, relay, console. **Built and tested with official MCP clients; the run on a real provider is still open** | A normal conversation on a real provider reads a granted file; where the plan allows, an approved command runs |
| **2. Connect without friction** | OAuth 2.1 server with local approval (opens Gemini and Grok), guided tunnel setup for ChatGPT (**built, tested with a stand-in for OpenAI's client**), ready-made downloads for Windows, macOS and Linux (**prepared for 0.1.0, not published yet**), Gemini through Antigravity and the clipboard (**built, tested without Google's programs**) | Setup in under five minutes on a clean Windows machine |
| **3. Narrow the blast radius** | OS sandbox for commands (Landlock, macOS sandbox, Windows AppContainer), network off by default, results that survive a restart | Escape tests pass on each system |
| **4. Extend** | MCP servers, skills and plugins from a repository (**built, tested on a sample repository**), click-only browser helper for the relay, persistent index | A third-party plugin works without core changes |
| **4b. Many things at once** | Batches, background commands, helper agents, full access as a choice (**built, tested on Windows, macOS and Linux with a stand-in for Codex**) | A real chat finishes a task with several agents |
| **5. Harden** | Outside security review, long-run reliability data, stable protocol 1.0 | Published report |

Production readiness is not claimed before phase 5.
