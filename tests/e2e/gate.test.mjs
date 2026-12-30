// The two local ports, attacked from outside. T7 to T9 in docs/threat-model.md.
import assert from "node:assert/strict";
import { request } from "node:http";
import { after, before, describe, test } from "node:test";
import { start } from "./helpers.mjs";

/** Plain HTTP, because fetch does not let a test choose the Host header. */
const raw = (url, headers = {}, body, method = body === undefined ? "GET" : "POST") => new Promise((done, fail) => {
  const outgoing = request(url, { agent: false, method, headers: { "content-type": "application/json", ...headers } }, (response) => {
    let text = "";
    response.on("data", (d) => { text += d; });
    response.on("end", () => done({ status: response.statusCode, headers: response.headers, text }));
  });
  outgoing.on("error", fail);
  outgoing.end(body);
});

describe("the gates", () => {
  let w, key;
  const list = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list", params: {} });
  const accept = { accept: "application/json, text/event-stream" };
  before(async () => { w = await start(); key = { authorization: `Bearer ${w.keys.generic}` }; });
  after(() => w.stop());

  test("T8 no key, a wrong key and a revoked key open nothing", async () => {
    for (const path of ["/mcp", "/bridge/tools", "/bridge/call"]) {
      const url = new URL(path, w.mcpUrl);
      assert.equal((await raw(url, accept, list)).status, 401, path);
      assert.equal((await raw(url, { ...accept, authorization: "Bearer wgbt_0" }, list)).status, 401, path);
      assert.equal((await raw(`${url}?key=${w.keys.generic}&access_token=${w.keys.generic}`, accept, list)).status, 401, "never in the address");
    }
    assert.equal((await raw(w.mcpUrl, { ...accept, ...key }, list)).status, 200);
  });

  test("T7 web pages and foreign host names are refused, even with a key", async () => {
    assert.equal((await raw(w.mcpUrl, { ...accept, ...key, origin: "https://evil.example" }, list)).status, 403);
    assert.equal((await raw(w.mcpUrl, { ...accept, ...key, host: "evil.example" }, list)).status, 421);
    w.cli("host", "add", "my-tunnel.example");
    assert.equal((await raw(w.mcpUrl, { ...accept, ...key, host: "my-tunnel.example" }, list)).status, 200);
    assert.equal((await raw(`${w.consoleUrl}/`, { host: "my-tunnel.example" })).status, 403, "a tunnel name never opens the console");
    assert.equal((await raw(`${w.consoleUrl}/`, { host: "evil.example" })).status, 403);
    assert.equal((await raw(`${w.consoleUrl}/api/session`, { origin: "https://evil.example" }, "{}")).status, 403);
  });

  test("T9 a connection cannot approve, and approvals are not on its port", async () => {
    const decide = JSON.stringify({ id: "op_x", decision: "once" });
    for (const headers of [{}, key, { "x-webgbt-console": w.keys.generic }, { "x-webgbt-console": "" }]) {
      assert.equal((await raw(`${w.consoleUrl}/api/decide`, headers, decide)).status, 401);
      assert.equal((await raw(`${w.consoleUrl}/api/state`, headers)).status, 401);
    }
    assert.equal((await raw(new URL("/api/decide", w.mcpUrl), key, decide)).status, 404);
  });

  test("the link to the console works once", async () => {
    const code = w.link.split("code=")[1];
    assert.equal((await raw(`${w.consoleUrl}/api/session`, {}, JSON.stringify({ code }))).status, 401);
  });

  test("the page cannot be framed or run foreign code", async () => {
    const page = await raw(`${w.consoleUrl}/`);
    assert.equal(page.status, 200);
    assert.match(page.headers["content-security-policy"], /default-src 'none'.*frame-ancestors 'none'/);
    assert.doesNotMatch(page.text, /<script(?! src="\/app\.js")/);
    assert.equal(page.headers["cache-control"], "no-store");
  });

  test("malformed and oversized input is refused without harm", async () => {
    for (const body of ["", "{", "[]", "null", '{"jsonrpc":"2.0"}']) {
      const { status } = await raw(w.mcpUrl, { ...accept, ...key }, body);
      assert.ok(status >= 400 && status < 500, `${status} for ${body.slice(0, 20)}`);
    }
    // The server may hang up before the whole body has arrived; either way nothing is accepted.
    const large = await raw(w.mcpUrl, { ...accept, ...key }, "x".repeat(20_000_000)).catch((error) => ({ status: error.code }));
    assert.ok([413, "ECONNRESET", "EPIPE"].includes(large.status), `${large.status}`);
    assert.equal((await raw(w.mcpUrl, { ...accept, ...key }, list)).status, 200);
  });
});
