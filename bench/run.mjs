// Measures the release build from outside, with the official MCP client.
// Usage: cargo build --release && node bench/run.mjs [--write]
// Everything here is local: no provider, no tunnel, no model.
import { execFileSync } from "node:child_process";
import { readFileSync, statSync, writeFileSync } from "node:fs";
import { cpus, platform, release, totalmem } from "node:os";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
process.env.WEBGBT_BIN ??= join(root, "target/release", process.platform === "win32" ? "webgbt.exe" : "webgbt");
const { start, PROGRAM, textOf } = await import("../tests/e2e/helpers.mjs");
const { Client, StreamableHTTPClientTransport } = await import("../tests/e2e/node_modules/@modelcontextprotocol/client/dist/index.mjs");
const { StdioClientTransport } = await import("../tests/e2e/node_modules/@modelcontextprotocol/client/dist/stdio.mjs");

const modern = { versionNegotiation: { mode: { pin: "2026-07-28" } } };
const ms = (n) => `${n.toFixed(n < 10 ? 2 : 1)} ms`;
const kb = (n) => `${(n / 1024).toFixed(1)} KB`;

function memory(pid) {
  if (process.platform === "linux") return Number(/VmRSS:\s+(\d+)/.exec(readFileSync(`/proc/${pid}/status`, "utf8"))[1]) * 1024;
  if (process.platform === "darwin") return Number(execFileSync("ps", ["-o", "rss=", "-p", String(pid)], { encoding: "utf8" })) * 1024;
  return Number(execFileSync("powershell", ["-NoProfile", "-Command", `(Get-Process -Id ${pid}).WorkingSet64`], { encoding: "utf8" }));
}

async function latency(work, count, warmup = 20) {
  for (let i = 0; i < warmup; i++) await work(i);
  const times = [];
  for (let i = 0; i < count; i++) {
    const begin = performance.now();
    await work(i);
    times.push(performance.now() - begin);
  }
  times.sort((a, b) => a - b);
  return { count, p50: times[Math.floor(count * 0.5)], p95: times[Math.floor(count * 0.95)], max: times.at(-1) };
}

const begin = performance.now();
const w = await start();
const ready = performance.now() - begin;
const idle = memory(w.pid);

const client = new Client({ name: "bench", version: "1" }, modern);
await client.connect(new StreamableHTTPClientTransport(new URL(w.mcpUrl), { requestInit: { headers: { authorization: `Bearer ${w.keys.generic}` } } }));
const bridged = new Client({ name: "bench", version: "1" }, modern);
await bridged.connect(new StdioClientTransport({ command: PROGRAM, args: ["stdio", "--connection", "generic"], env: w.env }));

const read = (c) => c.callTool({ name: "read_file", arguments: { path: "demo/notes.txt" } });
const first = read(client);
await w.answer("session");
await first;
const quick = { cwd: "demo", ...(process.platform === "win32" ? { program: "whoami" } : { program: "true" }) };
const firstRun = client.callTool({ name: "run_command", arguments: quick });
await w.answer("session");
await firstRun;

const rows = {
  "read_file over HTTP": await latency(() => read(client), 500),
  "read_file through the stdio bridge": await latency(() => read(bridged), 500),
  "run_command, a program that does nothing": await latency(() => client.callTool({ name: "run_command", arguments: quick }), 100),
};

// Reliability: many calls at once, every answer checked.
let wrong = 0;
const total = 4000;
let next = 0;
const loadBegin = performance.now();
await Promise.all(Array.from({ length: 8 }, async () => {
  while (next < total) {
    const line = (next++ % 2) + 1;
    const result = await client.callTool({ name: "read_file", arguments: { path: "demo/notes.txt", start_line: line, max_lines: 1 } }).catch(() => null);
    if (!result || !textOf(result).startsWith(line === 1 ? "The launch code" : "Second line")) wrong++;
  }
}));
const loadSeconds = (performance.now() - loadBegin) / 1000;
const loaded = memory(w.pid);

// Context: what a model has to read, on this repository itself.
w.cli("folder", "add", "repo", root);
const ask = async (name, args) => {
  const pending = client.callTool({ name, arguments: args });
  const state = await w.api("/api/state");
  if (state.operations.some((o) => o.status === "awaiting_approval")) await w.answer("session");
  return textOf(await pending);
};
const firstLook = client.callTool({ name: "project_overview", arguments: { path: "repo" } });
await w.answer("session");
const overview = textOf(await firstLook);
const { tools } = await client.listTools();
const { text: primer } = await w.api("/api/primer");
const engine = "crates/webgbt-core/src/engine.rs";
const whole = statSync(join(root, engine)).size;
const outline = await ask("read_file", { path: `repo/${engine}`, outline: true });
const at = Number(/^(\d+): async fn approve/m.exec(outline)[1]);
const part = await ask("read_file", { path: `repo/${engine}`, start_line: at, max_lines: 45 });
const found = await ask("search", { path: "repo", query: "fn head_tail" });

await client.close();
await bridged.close();
await w.stop();

// Many things at once: eight programs of one second each, in one call.
const open = await start({ serve: ["--full-access"] });
const wide = new Client({ name: "bench", version: "1.0.0" });
await wide.connect(new StreamableHTTPClientTransport(new URL(open.mcpUrl), { requestInit: { headers: { authorization: `Bearer ${open.keys.generic}` } } }));
const second = { tool: "run_command", args: { cwd: "demo", program: "node", args: ["-e", "setTimeout(() => console.log('done'), 1000)"] } };
const batchBegin = performance.now();
const batch = textOf(await wide.callTool({ name: "run_many", arguments: { calls: Array.from({ length: 8 }, (_, n) => ({ ...second, args: { ...second.args, args: [...second.args.args, String(n)] } })) } }));
const batchTime = performance.now() - batchBegin;
if (batch.match(/^done$/gm)?.length !== 8) wrong++;
await wide.close();
await open.stop();

const text = `# Benchmarks

Written by \`node bench/run.mjs --write\` on ${new Date().toISOString().slice(0, 10)}. Version ${JSON.parse(execFileSync("cargo", ["metadata", "--no-deps", "--format-version", "1"], { cwd: root, encoding: "utf8" })).packages[0].version}, release build.
Machine: ${platform()} ${release()}, ${cpus()[0].model.trim()}, ${cpus().length} CPUs, ${Math.round(totalmem() / 2 ** 30)} GB.

**These are local measurements with the official MCP client in the place of a chat.** They leave out the tunnel, the provider and the model, which will take most of the time in real use. No real provider has been measured yet.

## Size and memory

| What | Value |
| --- | --- |
| Program file | ${(statSync(PROGRAM).size / 2 ** 20).toFixed(1)} MB |
| Memory when idle | ${(idle / 2 ** 20).toFixed(1)} MB |
| Memory after ${total + 1200} calls | ${(loaded / 2 ** 20).toFixed(1)} MB |
| Set-up commands and start, until the console link appears | ${ms(ready)} |

## Time for one call, already approved

| Call | Runs | Median | 95th percentile | Slowest |
| --- | ---: | ---: | ---: | ---: |
${Object.entries(rows).map(([name, r]) => `| ${name} | ${r.count} | ${ms(r.p50)} | ${ms(r.p95)} | ${ms(r.max)} |`).join("\n")}

## Many things at once

Eight commands that take one second each, in one \`run_many\` call: **${ms(batchTime)}** until all results are there.

## Reliability

${total} reads from 8 callers at once: **${total - wrong} correct, ${wrong} wrong or lost**, ${Math.round(total / loadSeconds)} calls a second.

## Context

Measured in bytes on this repository. Tokens depend on the model; four bytes to a token is a common rough guide for English and code.

| What the model reads | Size |
| --- | ---: |
| All tool definitions over MCP | ${kb(JSON.stringify(tools).length)} |
| Starting message of the relay | ${kb(primer.length)} |
| Project overview in one call | ${kb(overview.length)} |
| \`engine.rs\` as a whole | ${kb(whole)} |
| The same question answered by outline and one part | ${kb(outline.length + part.length)} |
| Finding one function in the repository | ${kb(found.length)} |
`;
console.log(text);
if (wrong) process.exitCode = 1;
if (process.argv.includes("--write")) writeFileSync(join(root, "docs/benchmarks.md"), text);
