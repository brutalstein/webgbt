# ADR 6: Operations are explicit, and never run twice by accident

**Status:** accepted, 2026-12-30

**Context.** MCP 2026-07-28 is stateless: a client that loses a response sends a new request with a new id. For a command, that could mean running it twice.

**Decision.** Each call becomes an operation keyed by connection, tool and exact arguments. An identical call joins one that is waiting or running. If a finished result was never delivered, an identical call receives it instead of running again. After delivery, the same call is new and needs a new approval.

A client that disconnects before it was given an `operation_id` cancels the operation. Once it has the id, the operation continues without it.

**Consequences.** After a crash we cannot know whether a command finished. The log then marks it as interrupted with unknown outcome, and nothing is replayed.
