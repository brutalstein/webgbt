// The direct ChatGPT connection, with a stand-in for OpenAI's tunnel-client.
// It shows that WebGBT starts, watches and ends the client correctly. It does
// not show that OpenAI's service accepts it.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, describe, test } from "node:test";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { start, textOf, TUNNEL, useFakeTunnel } from "./helpers.mjs";

describe("the ChatGPT tunnel", () => {
  let w;
  before(async () => {
    w = await start({ connections: [] });
    useFakeTunnel(w.home);
  });
  after(() => w.stop());

  const reach = async (state, detail) => {
    for (let i = 0; i < 100; i++) {
      const { tunnel } = await w.api("/api/state");
      if (tunnel.state === state && (detail === undefined || tunnel.detail.includes(detail))) return tunnel;
      await new Promise((done) => setTimeout(done, 100));
    }
    throw new Error(`never ${state}: ${JSON.stringify((await w.api("/api/state")).tunnel)}`);
  };
  const health = () => readFileSync(join(w.home, "state", "tunnel-health-url"), "utf8").trim();

  test("wrong values are refused before anything starts", async () => {
    await assert.rejects(w.api("/api/tunnel", { id: "tunnel_1 --mcp.command=x", key: "sk-good" }), /not a tunnel ID/);
    await assert.rejects(w.api("/api/tunnel", { id: TUNNEL, key: "hello" }), /not an OpenAI key/);
    await assert.rejects(w.api("/api/tunnel", { id: TUNNEL }), /missing/);
  });

  test("connects, and a chat reads and runs through it after approval", async () => {
    await w.api("/api/tunnel", { id: `  ${TUNNEL}\n`, key: "sk-good" });
    await reach("connected");
    const chat = new Client({ name: "chat", version: "1" });
    await chat.connect(new StreamableHTTPClientTransport(new URL(`${health()}/chatgpt`)));
    const [read] = await Promise.all([
      chat.callTool({ name: "read_file", arguments: { path: "demo/notes.txt" } }),
      w.answer("session", (o) => o.connection === "chatgpt"),
    ]);
    assert.match(textOf(read), /PINEAPPLE-42/);
    const run = (n) => chat.callTool({ name: "run_command", arguments: { cwd: "demo", program: "node", args: ["-p", `${n}*2`] } });
    const [first] = await Promise.all([run(21), w.answer("all_commands")]);
    assert.match(textOf(first), /42/);
    assert.match(textOf(await run(50)), /100/, "the second command needs no answer");
    await chat.close();
  });

  test("secrets stay out of the command line, the log and the console", async () => {
    const seen = await (await fetch(`${health()}/seen`)).json();
    const key = readFileSync(join(w.home, "keys", "chatgpt"), "utf8");
    const places = [seen.args.join(" "), JSON.stringify(await w.api("/api/state")), readFileSync(join(w.home, "audit.jsonl"), "utf8"), readFileSync(join(w.home, "config.toml"), "utf8")];
    for (const text of places) assert.ok(!text.includes("sk-good") && !text.includes(key));
    assert.ok(!seen.env.includes("WEBGBT_HOME"), "only a short list of variables is passed on");
  });

  test("a refused key is told apart from a broken client", async () => {
    await w.api("/api/tunnel", { id: TUNNEL, key: "sk-forbidden" });
    await reach("refused", "403");
    await w.api("/api/tunnel", { id: TUNNEL, key: "sk-crash" });
    await reach("failed", "fatal: cannot start");
  });

  test("disconnecting ends the client and forgets the key", async () => {
    await w.api("/api/tunnel", { id: TUNNEL, key: "sk-good" });
    await reach("connected");
    const url = health();
    await w.api("/api/tunnel", {});
    await reach("off");
    await assert.rejects(async () => {
      for (let i = 0; i < 50; i++) { await fetch(`${url}/seen`); await new Promise((done) => setTimeout(done, 100)); }
    });
    assert.ok(!existsSync(join(w.home, "openai-tunnel.key")));
  });
});
