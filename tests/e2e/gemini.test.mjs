// Gemini's two ways: Antigravity over its settings file, and the website over
// the real clipboard of Windows and macOS. No Google program or page is used.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { Client } from "@modelcontextprotocol/client";
import { StdioClientTransport } from "@modelcontextprotocol/client/stdio";
import { start, textOf } from "./helpers.mjs";

test("Antigravity's settings gain a server that works, and lose only that one", async () => {
  const w = await start({ serve: ["--full-access"], connections: [] });
  const env = { ...w.env, HOME: w.home, USERPROFILE: w.home };
  const cli = (...args) => execFileSync(w.program, args, { env, encoding: "utf8", stdio: "pipe" });
  const path = join(w.home, ".gemini", "config", "mcp_config.json");
  const settings = () => JSON.parse(readFileSync(path, "utf8"));
  mkdirSync(join(path, ".."), { recursive: true });

  writeFileSync(path, "{ not json");
  assert.throws(() => cli("connect", "antigravity"), /left as it is/);
  assert.equal(readFileSync(path, "utf8"), "{ not json");

  const others = { theme: "dark", mcpServers: { other: { command: "x" } } };
  writeFileSync(path, JSON.stringify(others));
  const said = cli("connect", "antigravity");
  assert.match(said, /webgbt\/\*/);
  assert.doesNotMatch(said, /wgbt_/, "the key stays in its file");
  assert.deepEqual(settings().mcpServers.other, others.mcpServers.other);

  const { command, args } = settings().mcpServers.webgbt;
  const client = new Client({ name: "stand-in", version: "1" });
  await client.connect(new StdioClientTransport({ command, args, env }));
  const result = await client.callTool({ name: "read_file", arguments: { path: join(w.project, "notes.txt") } });
  assert.match(textOf(result), /PINEAPPLE-42/);
  await client.close();

  cli("disconnect", "antigravity");
  assert.deepEqual(settings(), others);
  await w.stop();
});

const clipboards = {
  win32: {
    set: (text) => execFileSync("powershell", ["-NoProfile", "-Command", "$input | Out-String | Set-Clipboard"], { input: text }),
    get: () => execFileSync("powershell", ["-NoProfile", "-Command", "Get-Clipboard -Raw"], { encoding: "utf8" }),
  },
  darwin: { set: (text) => execFileSync("pbcopy", { input: text }), get: () => execFileSync("pbpaste", { encoding: "utf8" }) },
};
const board = clipboards[process.platform];

test("copy a block, paste the result", { skip: !board && "this system has no clipboard here" }, async () => {
  const w = await start({ serve: ["--full-access"], connections: [] });
  const quiet = async () => (await w.api("/api/state")).clipboard;
  assert.equal((await quiet()).on, false, "off until it is wanted");
  assert.doesNotMatch((await w.api("/api/primer")).text, /"code"/);
  await w.api("/api/clipboard", { on: true });
  const until = async (stage) => {
    for (let i = 0; i < 100; i++) {
      const now = await quiet();
      if (now.stage === stage) return now;
      await new Promise((done) => setTimeout(done, 100));
    }
    throw new Error(`the clipboard never got to "${stage}": ${JSON.stringify(await quiet())}`);
  };
  await until("waiting");
  const [, code] = /"code":"([0-9a-f]+)"/.exec((await w.api("/api/primer")).text);
  const block = (extra) => JSON.stringify({ v: 1, ...extra, id: "1", tool: "read_file", args: { path: "demo/notes.txt" } });
  board.set(block({}));
  await until("nocode");
  board.set(block({ code }));
  await until("ready");
  assert.match(board.get(), /webgbt-result[\s\S]*PINEAPPLE-42/);
  await w.stop();
});
