# Benchmarks

Written by `node bench/run.mjs --write` on 2026-12-31. Version 0.1.0, release build.
Machine: linux 6.18.44-fc-v5796, Intel(R) Xeon(R) Processor @ 2.10GHz, 4 CPUs, 16 GB.

**These are local measurements with the official MCP client in the place of a chat.** They leave out the tunnel, the provider and the model, which will take most of the time in real use. No real provider has been measured yet.

## Size and memory

| What | Value |
| --- | --- |
| Program file | 13.0 MB |
| Memory when idle | 11.5 MB |
| Memory after 5200 calls | 16.6 MB |
| Set-up commands and start, until the console link appears | 71.1 ms |

## Time for one call, already approved

| Call | Runs | Median | 95th percentile | Slowest |
| --- | ---: | ---: | ---: | ---: |
| read_file over HTTP | 500 | 1.46 ms | 1.89 ms | 5.51 ms |
| read_file through the stdio bridge | 500 | 0.94 ms | 1.29 ms | 3.49 ms |
| run_command, a program that does nothing | 100 | 2.55 ms | 2.95 ms | 4.41 ms |

## Many things at once

Eight commands that take one second each, in one `run_many` call: **1061.9 ms** until all results are there.

## Reliability

4000 reads from 8 callers at once: **4000 correct, 0 wrong or lost**, 1810 calls a second.

## Context

Measured in bytes on this repository. Tokens depend on the model; four bytes to a token is a common rough guide for English and code.

| What the model reads | Size |
| --- | ---: |
| All tool definitions over MCP | 7.7 KB |
| Starting message of the relay | 2.8 KB |
| Project overview in one call | 4.8 KB |
| `engine.rs` as a whole | 35.6 KB |
| The same question answered by outline and one part | 5.9 KB |
| Finding one function in the repository | 0.2 KB |
