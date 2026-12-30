# Roadmap

Each phase ends with evidence, not with a feature list. A phase is done when its exit test has been run and its result is in the repository.

| Phase | Content | Exit test |
| --- | --- | --- |
| **0. Research** ✅ | Providers, terms, competitors, architecture | This folder |
| **1. Prove the mechanism** (current) | Engine, file and command tools, MCP over HTTP and stdio, relay, console | A normal conversation on a real provider reads a granted file; where the plan allows, an approved command runs |
| **2. Connect without friction** | OAuth 2.1 server with local approval (opens Gemini and Grok), guided tunnel setup, signed installers for Windows, macOS and Linux | Setup in under five minutes on a clean Windows machine |
| **3. Narrow the blast radius** | OS sandbox for commands (Landlock, macOS sandbox, Windows AppContainer), network off by default, undo for edits | Escape tests pass on each system |
| **4. Extend** | Upstream MCP servers as plugins (Codaris first), click-only browser helper for the relay, persistent index | A third-party plugin works without core changes |
| **5. Harden** | Outside security review, long-run reliability data, stable protocol 1.0 | Published report |

Production readiness is not claimed before phase 5.
