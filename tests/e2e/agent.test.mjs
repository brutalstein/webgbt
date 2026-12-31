// Full access and many things at once, over the official MCP client.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, describe, test } from "node:test";
import { Client, StreamableHTTPClientTransport } from "@modelcontextprotocol/client";
import { start, textOf } from "./helpers.mjs";

const slashes = (path) => path.replaceAll("\\", "/");

describe("full access", () => {
  let w, client, programs;
  before(async () => {
    programs = mkdtempSync(join(tmpdir(), "webgbt-programs-"));
    const script = join(import.meta.dirname, "fake-codex.mjs");
    if (process.platform === "win32") writeFileSync(join(programs, "codex.cmd"), `@"${process.execPath}" "${script}" %*\r\n`);
    else {
      writeFileSync(join(programs, "codex"), `#!/bin/sh\nexec "${process.execPath}" "${script}" "$@"\n`);
      chmodSync(join(programs, "codex"), 0o755);
    }
    w = await start({ write: false, commands: false, serve: ["--full-access"], path: programs });
    client = new Client({ name: "test", version: "1" });
    await client.connect(new StreamableHTTPClientTransport(new URL(w.mcpUrl), { requestInit: { headers: { authorization: `Bearer ${w.keys.generic}` } } }));
  });
  after(async () => { await client.close(); await w.stop(); rmSync(programs, { recursive: true, force: true }); });
  const call = async (name, args) => {
    const result = await client.callTool({ name, arguments: args });
    return { ...result, text: textOf(result), ...result.structuredContent };
  };

  test("a chat still needs its key", async () => {
    const answer = await fetch(w.mcpUrl, { method: "POST", headers: { "content-type": "application/json" }, body: "{}" });
    assert.equal(answer.status, 401);
  });

  test("the tools say truthfully what they do", async () => {
    const { tools } = await client.listTools();
    const reading = Object.fromEntries(tools.map((t) => [t.name, t.annotations.readOnlyHint]));
    assert.deepEqual(
      [reading.read_many, reading.list_operations, reading.run_many, reading.start_agent, reading.stop_operation, reading.run_command],
      [true, true, false, false, false, false],
    );
  });

  test("files, edits and commands anywhere, all in one call and without a question", async () => {
    const elsewhere = slashes(w.home);
    const folder = slashes(w.project);
    const node = (code) => ({ tool: "run_command", args: { cwd: folder, program: "node", args: ["-e", code] } });
    const begun = Date.now();
    const done = await call("run_many", { calls: [
      { tool: "read_file", args: { path: `${folder}/notes.txt` } },
      { tool: "edit_files", args: { edits: [{ path: `${folder}/made/by/webgbt.txt`, old_text: "", new_text: "hi\n" }] } },
      ...[1, 2, 3, 4].map((n) => node(`setTimeout(() => console.log("answer", ${n} * 11), 1500)`)),
      { tool: "read_file", args: { path: `${elsewhere}/config.toml` } },
    ] });
    assert.equal(done.status, "ok", done.text);
    assert.match(done.text, /PINEAPPLE-42[\s\S]*Saved[\s\S]*answer 11[\s\S]*answer 22[\s\S]*answer 33[\s\S]*answer 44[\s\S]*own settings/);
    assert.ok(Date.now() - begun < 5500, "the four commands ran side by side");
    assert.equal(readFileSync(join(w.project, "made/by/webgbt.txt"), "utf8"), "hi\n");
    const state = await w.api("/api/state");
    assert.equal(state.full_access, true);
    assert.deepEqual(state.folders.map((f) => f.name), ["demo"]);
    assert.ok(state.operations.every((o) => o.status !== "awaiting_approval"));
  });

  test("a server runs in the background while a second call uses it", async () => {
    const server = "require('http').createServer((q, a) => a.end('pong')).listen(0, '127.0.0.1', function () { console.log('port', this.address().port); })";
    const up = await call("run_command", { cwd: slashes(w.project), program: "node", args: ["-e", server], background: true });
    assert.equal(up.status, "running", up.text);
    const port = /port (\d+)/.exec(up.text)[1];
    assert.equal(await (await fetch(`http://127.0.0.1:${port}/`)).text(), "pong");
    assert.match((await call("list_operations", {})).text, new RegExp(`1 under way\\n${up.operation_id}`));
    const stopped = await call("stop_operation", { operation_id: up.operation_id });
    assert.match(stopped.text, /port \d+/);
    await assert.rejects(fetch(`http://127.0.0.1:${port}/`));
  });

  test("two agents change one project at the same time, each on its own branch", async () => {
    const git = (...args) => execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", ...args], { cwd: w.project, encoding: "utf8" });
    git("init", "-q"); git("add", "notes.txt"); git("commit", "-qm", "first");
    const agent = (task) => ({ tool: "start_agent", args: { folder: slashes(w.project), task, separate_copy: true } });
    const done = await call("run_many", { calls: [agent("Write the docs"), agent("Fix the tests")] });
    assert.equal(done.status, "ok", done.text);
    assert.match(done.text, /Report: Write the docs is done with danger-full-access[\s\S]*Report: Fix the tests is done/);
    assert.equal(done.text.match(/\?\? agent-was-here\.txt/g).length, 2, done.text);
    assert.equal(git("branch", "--list", "webgbt/*").trim().split("\n").length, 2);
    assert.equal(existsSync(join(w.project, "agent-was-here.txt")), false);
    assert.doesNotMatch(git("status", "--short"), /worktrees/);
  });

  test("the page can end it, and then everything asks again", async () => {
    await w.api("/api/full-access", { on: false });
    const refused = await call("read_file", { path: `${slashes(w.home)}/anything.txt` });
    assert.match(refused.code, /outside_root|invalid_arguments/, "Windows' temporary folder has a short name");
    const pending = call("read_file", { path: "demo/notes.txt" });
    await w.answer("once");
    assert.equal((await pending).status, "ok");
    assert.match(w.cli("verify-log"), /unchanged/);
  });
});

test("a computer without Codex says how to get it", async () => {
  const w = await start({ serve: ["--full-access"], connections: [] });
  const text = "```webgbt\n" + JSON.stringify({ v: 1, id: "1", tool: "start_agent", args: { folder: "demo", task: "x" } }) + "\n```";
  const { items } = await w.api("/api/relay", { text });
  assert.match(items[0].text, /not installed[\s\S]*codex login/);
  await w.stop();
});
