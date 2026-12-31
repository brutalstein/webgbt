# ADR 10: Many things at once

**Status:** accepted, 2026-12-31

**Context.** A web chat sends one tool call and waits for it. Providers end a call after about a minute, and every round trip costs the user time and the model context. An agent has to look at ten places at once, keep a server running while it tests, and hand out work that does not depend on each other.

**Decision.** Everything is an operation, and operations are independent of the call that began them. On top of that:

1. **Batches.** `read_many` and `run_many` take up to 20 calls and run them side by side. Each call inside is a normal operation with its own policy check, log entry and result; the batch only starts them and puts the results together. Two tools instead of one, so that a batch of reads is truthfully announced as read-only.
2. **Background commands.** `run_command` with `background` keeps running until it is stopped: development servers, watchers. It has no time limit and takes no place in the queue.
3. **Live output.** A result that is not ready yet comes with the output so far, for commands and for batches.
4. **Overview and stop.** `list_operations` shows what runs and what ended, also to a new chat of the same connection. `stop_operation` ends one.
5. **Helper agents.** `start_agent` gives a self-contained task to an agent program on this computer. The first is OpenAI's Codex CLI in its documented non-interactive mode, installed and signed in by the user. With `separate_copy`, each agent works in its own git worktree and branch, so several can change one project without touching each other's files. The web chat stays the one that splits the work, reads the results and merges.
6. **Edits meet the newest file.** Edits are applied one after another. When nobody was shown a diff (full access), an edit is worked out again on the file as it is at that moment, so two edits from one batch to different places of a file both succeed.

**Limits.** 8 file calls, 8 commands and 4 agents at a time; the rest waits in line. All three can be changed.

**What this does not do.** It does not make the provider's model think in parallel, and does not avoid its quotas: a batch is one call because it is one call. Helper agents use the allowance of the account they are signed in to.

**Rejected.**

- *Starting several web chats by automation.* Providers forbid automated use of their pages ([ADR 2](0002-no-page-automation.md)).
- *Google's Antigravity CLI as a helper agent.* Its terms forbid access through third-party tools, and Google has not answered publicly whether a local program may start its command line. Antigravity itself can use WebGBT, which its documentation provides for.
- *A scheduler with dependencies between calls.* The model already decides what comes next, and a chain of commands is one script.
