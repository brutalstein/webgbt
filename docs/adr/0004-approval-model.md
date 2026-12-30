# ADR 4: Approvals live on this computer, and stay out of the model's reach

**Status:** accepted, 2026-12-30

**Context.** Provider confirmations differ by plan, can be remembered or switched off, and cannot show local facts such as a resolved program path. The model may be steered by text it reads.

**Decision.**

- Default deny: no folder, no access. A folder is read-only until writing or commands are switched on for it.
- Reading asks once for each connection and folder, for this session. That is the consent before local data goes to a provider.
- Every edit asks. Every command asks; an identical command may be allowed for the session.
- The console session secret exists only in memory. It is not written to disk, so a file tool cannot find it.
- Keys for connections can call tools and can never approve.

**Consequences.** Someone must be at the computer for writes and commands. An approved command runs with the user's own rights and could itself reach other local services, so approving a command is a real decision. An OS sandbox is planned to narrow that.
