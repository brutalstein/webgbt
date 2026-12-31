# Benchmarks

Written by `node bench/run.mjs --write` on 2026-12-31. Version 0.1.0, release build.
Machine: linux 6.18.44-fc-v5796, Intel(R) Xeon(R) Processor @ 2.10GHz, 4 CPUs, 16 GB.

**These are local measurements with the official MCP client in the place of a chat.** They leave out the tunnel, the provider and the model, which will take most of the time in real use. No real provider has been measured yet.

## Size and memory

| What | Value |
| --- | --- |
| Program file | 12.4 MB |
| Memory when idle | 10.9 MB |
| Memory after 5200 calls | 15.6 MB |
| Set-up commands and start, until the console link appears | 71.3 ms |

## Time for one call, already approved

| Call | Runs | Median | 95th percentile | Slowest |
| --- | ---: | ---: | ---: | ---: |
| read_file over HTTP | 500 | 1.64 ms | 2.31 ms | 5.31 ms |
| read_file through the stdio bridge | 500 | 1.01 ms | 1.40 ms | 5.07 ms |
| run_command, a program that does nothing | 100 | 2.69 ms | 3.11 ms | 4.16 ms |

## Reliability

4000 reads from 8 callers at once: **4000 correct, 0 wrong or lost**, 1748 calls a second.

## Context

Measured in bytes on this repository. Tokens depend on the model; four bytes to a token is a common rough guide for English and code.

| What the model reads | Size |
| --- | ---: |
| All tool definitions over MCP | 5.1 KB |
| Starting message of the relay | 1.9 KB |
| Project overview in one call | 5.0 KB |
| `engine.rs` as a whole | 28.1 KB |
| The same question answered by outline and one part | 5.1 KB |
| Finding one function in the repository | 0.2 KB |
