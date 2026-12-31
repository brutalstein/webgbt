// Extensions as a chat uses them: an official MCP client outside, an official
// MCP server inside, WebGBT between them.
import assert from "node:assert/strict";
import { join } from "node:path";
import { after, before, describe, test } from "node:test";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { start, textOf } from "./helpers.mjs";

describe("extensions", () => {
  let w, chat;
  before(async () => {
    w = await start({ write: false, commands: false });
    chat = new Client({ name: "chat", version: "1" });
    await chat.connect(new StreamableHTTPClientTransport(new URL(w.mcpUrl), { requestInit: { headers: { authorization: `Bearer ${w.keys.generic}` } } }));
  });
  after(async () => { await chat.close(); await w.stop(); });

  const names = async () => (await chat.listTools()).tools.map((t) => t.name);

  test("the tools appear only after the user switches them on", async () => {
    assert.ok(!(await names()).includes("call_tool"));
    w.cli("extensions", "on");
    const tools = (await chat.listTools()).tools;
    const call = tools.find((t) => t.name === "call_tool");
    assert.equal(call.annotations.readOnlyHint, false, "a tool of others is never announced as harmless");
    assert.equal(tools.find((t) => t.name === "find_tools").annotations.readOnlyHint, true);
  });

  test("a server is added, found, called and listed", async () => {
    const add = chat.callTool({ name: "enable_extension", arguments: { name: "small", servers: [{ program: "node", args: [join(import.meta.dirname, "small-server.mjs")] }] } });
    const [added, card] = await Promise.all([add, w.answer("once")]);
    assert.match(textOf(added), /small\/main\/shout/);
    assert.match(card.preview, /small-server\.mjs/);
    assert.match(textOf(await chat.callTool({ name: "find_tools", arguments: { query: "loudly" } })), /arguments: /);
    const [called] = await Promise.all([chat.callTool({ name: "call_tool", arguments: { tool: "small/main/shout" } }), w.answer("once")]);
    assert.match(textOf(called), /HELLO/);
    assert.match(w.cli("extensions", "list"), /small {2}enabled {2}1 tools/);
  });

  test("switched off again, nothing of it can be called", async () => {
    w.cli("extensions", "off");
    assert.ok(!(await names()).includes("call_tool"));
    const refused = await chat.callTool({ name: "call_tool", arguments: { tool: "small/main/shout" } });
    assert.equal(refused.isError, true);
  });
});
