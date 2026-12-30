# ADR 5: Files are reached through directory handles, not checked path strings

**Status:** accepted, 2026-12-30

**Context.** "Resolve the path, compare the prefix, then open" leaves a gap between check and use, and symlinks or junctions can slip through it.

**Decision.** Every open goes through a `cap-std` directory handle for the granted folder. Paths are also resolved inside that handle first, so that a link named `notes.txt` pointing at `.env` is judged by its target.

**Consequences.** Escapes fail in the open itself. A hard link to a secret file inside the folder has no detectable origin; content redaction is the second line for that.
