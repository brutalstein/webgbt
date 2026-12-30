# ADR 3: Rust, one binary, few dependencies

**Status:** accepted, 2026-12-30

| Option | For | Against |
| --- | --- | --- |
| **Rust** | Small idle footprint, one file, `cap-std` handle-based file access, official MCP SDK, matches the author's other projects | Slower builds |
| Go | One file, simple concurrency, `os.Root` | Heavier idle memory, no equivalent reuse with the author's code |
| TypeScript | Fastest to write, reference MCP SDK | Needs a runtime, larger memory, path-string checks |
| Python | Common in this field | Runtime packaging on Windows |

**Decision.** Rust workspace with five crates. Measured size, memory and latency are in [benchmarks](../benchmarks.md).
