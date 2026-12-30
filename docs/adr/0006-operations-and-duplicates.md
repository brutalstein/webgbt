# ADR 6: Operations are explicit, and never run twice by accident

**Status:** accepted, 2026-12-30

**Context.** MCP 2026-07-28 is stateless: a client that loses a response sends a new request with a new id. For a command, that could mean running it twice. This is not theoretical: one operator's log of about 187,000 calls from ChatGPT's web client shows [22 to 26% of calls that took 60 s or longer being sent again with identical arguments](https://community.openai.com/t/web-client-connection-interrupted-with-a-custom-mcp-connector-server-side-evidence-from-187k-tool-calls-follow-up-to-the-closed-topic-1388400/1405722).

**Decision.** Each call becomes an operation keyed by connection, tool and exact arguments. An identical call joins one that is waiting or running. If a finished result was never delivered, an identical call receives it instead of running again. After delivery, the same call is new and needs a new approval.

No call holds its connection longer than 40 s by default, which stays under the 60 s seen there. A client that disconnects before it was given an `operation_id` cancels the operation. Once it has the id, the operation continues without it.

**Consequences.** After a crash we cannot know whether a command finished. The log then marks it as interrupted with unknown outcome, and nothing is replayed.
