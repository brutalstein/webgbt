# Benchmarks

Written by `node bench/run.mjs --write` on 2026-12-30. Version 0.1.0, release build.
Machine: linux 6.18.44-fc-v5796, Intel(R) Xeon(R) Processor @ 2.60GHz, 4 CPUs, 16 GB.

**These are local measurements with the official MCP client in the place of a chat.** They leave out the tunnel, the provider and the model, which will take most of the time in real use. No real provider has been measured yet.

## Size and memory

| What | Value |
| --- | --- |
| Program file | 9.9 MB |
| Memory when idle | 8.5 MB |
| Memory after 5200 calls | 15.1 MB |
| Set-up commands and start, until the console link appears | 82.1 ms |

## Time for one call, already approved

| Call | Runs | Median | 95th percentile | Slowest |
| --- | ---: | ---: | ---: | ---: |
| read_file over HTTP | 500 | 1.14 ms | 1.37 ms | 4.90 ms |
| read_file through the stdio bridge | 500 | 0.65 ms | 0.76 ms | 2.48 ms |
| run_command, a program that does nothing | 100 | 2.22 ms | 2.50 ms | 3.79 ms |

## Reliability

4000 reads from 8 callers at once: **4000 correct, 0 wrong or lost**, 1931 calls a second.

## Context

Measured in bytes on this repository. Tokens depend on the model; four bytes to a token is a common rough guide for English and code.

| What the model reads | Size |
| --- | ---: |
| All tool definitions over MCP | 5.1 KB |
| Starting message of the relay | 1.9 KB |
| Project overview in one call | 3.7 KB |
| `engine.rs` as a whole | 27.1 KB |
| The same question answered by outline and one part | 5.0 KB |
| Finding one function in the repository | 0.2 KB |
