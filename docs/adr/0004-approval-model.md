# ADR 4: Approvals live on this computer, and stay out of the model's reach

> For one's own computer this can be switched off as a whole, see [ADR 9](0009-full-access.md).

**Status:** accepted, 2026-12-30

**Context.** Provider confirmations differ by plan, can be remembered or switched off, and cannot show local facts such as a resolved program path. The model may be steered by text it reads.

**Decision.**

- Default deny: no folder, no access. A folder is read-only until writing or commands are switched on for it.
- Reading asks once for each connection and folder, for this session. That is the consent before local data goes to a provider.
- Edits ask, with the full diff. Edits in one folder may be allowed for the session, because each can be undone from the console. Files that other programs run by themselves (build scripts, CI files, `package.json`, shell scripts) always ask, and `.git` is closed.
- Every command asks; exactly the same command in the same folder may be allowed for the session.
- The console session secret exists only in memory. It is not written to disk, so a file tool cannot find it.
- Keys for connections can call tools and can never approve.

**Consequences.** Someone must be at the computer when something new is asked. Allowing edits *and* a test command for the session lets the chat work through a task by itself, and also lets it run code it has just written; the card says so. An approved command runs with the user's own rights and could itself reach other local services, so approving a command is a real decision. An OS sandbox is planned to narrow that.
