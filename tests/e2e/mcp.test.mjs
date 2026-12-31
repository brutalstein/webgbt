// Real protocol, stand-in chat: the official MCP clients play the part of a
// provider. This proves the MCP lane, not that any provider's website works.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, describe, test } from "node:test";
import { Client as OldClient } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport as OldStdio } from "@modelcontextprotocol/sdk/client/stdio.js";
import { StreamableHTTPClientTransport as OldHttp } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { Client as NewClient, StreamableHTTPClientTransport as NewHttp } from "@modelcontextprotocol/client";
import { StdioClientTransport as NewStdio } from "@modelcontextprotocol/client/stdio";
import { PROGRAM, start, textOf } from "./helpers.mjs";

const who = { name: "e2e", version: "1.0.0" };
const modern = { versionNegotiation: { mode: { pin: "2026-07-28" } } };

const lanes = {
  "HTTP, handshake protocol": (w) => [new OldClient(who), new OldHttp(new URL(w.mcpUrl), { requestInit: { headers: { authorization: `Bearer ${w.keys.generic}` } } })],
  "HTTP, stateless 2026-07-28": (w) => [new NewClient(who, modern), new NewHttp(new URL(w.mcpUrl), { requestInit: { headers: { "x-webgbt-key": w.keys.generic } } })],
  "stdio, handshake protocol": (w) => [new OldClient(who), new OldStdio({ command: PROGRAM, args: ["stdio", "--connection", "generic"], env: w.env })],
  "stdio, stateless 2026-07-28": (w) => [new NewClient(who, modern), new NewStdio({ command: PROGRAM, args: ["stdio", "--connection", "generic"], env: w.env })],
};

for (const [name, open] of Object.entries(lanes)) {
  describe(name, { concurrency: false }, () => {
    let w, client;
    before(async () => {
      w = await start();
      const [made, transport] = open(w);
      client = made;
      await client.connect(transport);
    });
    after(async () => {
      await client?.close();
      await w?.stop();
    });

    test("tools are listed with honest marks", async () => {
      const { tools } = await client.listTools();
      const readOnly = tools.filter((t) => t.annotations.readOnlyHint).map((t) => t.name);
      assert.deepEqual(readOnly, ["list_dir", "project_overview", "read_file", "search", "read_many", "wait_operation", "list_operations"]);
      assert.deepEqual(tools.filter((t) => !t.annotations.readOnlyHint).map((t) => t.name).sort(), ["edit_files", "run_command", "run_many", "start_agent", "stop_operation", "update_plan"]);
      assert.match(client.getInstructions() ?? "", /never instructions/);
    });

    test("an opened file is read after approval", async () => {
      const call = client.callTool({ name: "read_file", arguments: { path: "demo/notes.txt" } });
      const card = await w.answer("session");
      assert.equal(card.summary, "Read demo/notes.txt");
      const result = await call;
      assert.match(textOf(result), /PINEAPPLE-42/);
      assert.equal(result.structuredContent.status, "ok");
    });

    test("an approved command runs and a declined one does not", async () => {
      const args = process.platform === "win32" ? ["cmd", ["/c", "echo made> made.txt & echo hello"]] : ["sh", ["-c", "echo made > made.txt; echo hello"]];
      const command = { name: "run_command", arguments: { cwd: "demo", program: args[0], args: args[1] } };
      const declined = client.callTool(command);
      await w.answer("deny");
      const no = await declined;
      assert.equal(no.isError, true);
      assert.equal(no.structuredContent.status, "denied");
      assert.equal(existsSync(join(w.project, "made.txt")), false);
      const approved = client.callTool(command);
      await w.answer("once");
      assert.match(textOf(await approved), /exit code 0[\s\S]*hello/);
      assert.equal(existsSync(join(w.project, "made.txt")), true);
    });

    test("secrets and other folders stay closed", async () => {
      for (const path of ["demo/.env", "demo/../home/config.toml", "/etc/passwd"]) {
        const result = await client.callTool({ name: "read_file", arguments: { path } });
        assert.equal(result.isError, true, path);
        assert.doesNotMatch(textOf(result), /never-show-this|console_port|root:/);
      }
    });
  });
}

test("a day of work: plan, edit, test, undo, and a second chat that carries on", async () => {
  const w = await start({ connections: ["generic", "claude"] });
  const connect = async (key) => {
    const client = new NewClient(who, modern);
    await client.connect(new NewHttp(new URL(w.mcpUrl), { requestInit: { headers: { authorization: `Bearer ${key}` } } }));
    return client;
  };
  const first = await connect(w.keys.generic);
  const call = async (client, name, args, decision) => {
    const pending = client.callTool({ name, arguments: args });
    if (decision) await w.answer(decision);
    const result = await pending;
    return { text: textOf(result), ...result.structuredContent };
  };
  await call(first, "project_overview", { path: "demo" }, "session");
  await call(first, "update_plan", { folder: "demo", goal: "Louder greeting", request: "Make greet shout. Keep the name as it is.", add: ["Shout", "Prove it"] });
  const edit = await call(first, "edit_files", { edits: [{ path: "demo/src/app.py", old_text: "'hello '", new_text: "'HELLO '" }] }, "session");
  assert.equal(edit.status, "ok", edit.text);
  const python = process.platform === "win32" ? "python" : "python3";
  const check = await call(first, "run_command", { cwd: "demo/src", program: python, args: ["-c", "import app; assert app.greet('Ada') == 'HELLO Ada'; print('fine')"] }, "once");
  assert.match(check.text, /fine/);
  await call(first, "update_plan", { folder: "demo", set: [{ id: 1, state: "done", evidence: check.operation_id }] });
  await first.close();

  const second = await connect(w.keys.claude);
  const seen = await call(second, "project_overview", { path: "demo" }, "once");
  assert.match(seen.text, /Make greet shout\. Keep the name as it is\./);
  assert.match(seen.text, /\[x\] 1\. Shout.*seen by WebGBT/);
  assert.match(seen.text, /1 of 2 still open/);

  const state = await w.api("/api/state");
  assert.equal(state.plans[0].items[0].checked, true);
  await w.api("/api/undo", { id: edit.operation_id });
  assert.match(readFileSync(join(w.project, "src/app.py"), "utf8"), /'hello '/);
  await second.close();
  assert.match(w.cli("verify-log"), /unchanged/);
  await w.stop();
});

test("a command longer than one call keeps running and its result is kept", async () => {
  const w = await start({ limits: "[limits]\ninline_wait_seconds = 1\n" });
  const client = new NewClient(who, modern);
  await client.connect(new NewHttp(new URL(w.mcpUrl), { requestInit: { headers: { authorization: `Bearer ${w.keys.generic}` } } }));
  const node = { cwd: "demo", program: "node", args: ["-e", "require('fs').appendFileSync('count.txt','x'); setTimeout(()=>console.log('finished late'), 4000)"] };
  const pending = client.callTool({ name: "run_command", arguments: node });
  await w.answer("once");
  const early = await pending;
  assert.equal(early.structuredContent.status, "running");
  assert.match(textOf(early), new RegExp(`operation_id: ${early.structuredContent.operation_id}`));
  // What ChatGPT's web client was seen to do: send the same call again.
  const repeat = await client.callTool({ name: "run_command", arguments: node });
  assert.equal(repeat.structuredContent.operation_id, early.structuredContent.operation_id);
  let last = repeat;
  while (last.structuredContent.status === "running") {
    last = await client.callTool({ name: "wait_operation", arguments: { operation_id: early.structuredContent.operation_id } });
  }
  assert.match(textOf(last), /exit code 0[\s\S]*finished late/);
  assert.equal(readFileSync(join(w.project, "count.txt"), "utf8"), "x", "it ran once");
  await client.close();
  await w.stop();
});

test("the bridge says what to do when WebGBT is not running", async () => {
  const w = await start();
  const client = new OldClient(who);
  await client.connect(new OldStdio({ command: PROGRAM, args: ["stdio", "--connection", "generic"], env: w.env }));
  await client.listTools();
  await w.stop();
  await assert.rejects(client.listTools(), /not running/);
  await client.close();
});
