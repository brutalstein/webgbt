#!/usr/bin/env node
// Stands in for OpenAI's tunnel-client: same arguments, same health report, but
// no OpenAI. Every call it receives on /chatgpt goes to WebGBT the way the real
// client sends it, with the header it was told to add.
import { writeFileSync } from "node:fs";
import { createServer } from "node:http";

const args = process.argv.slice(2);
const value = (name) => args[args.indexOf(name) + 1];
const secret = (text) => (text.startsWith("env:") ? process.env[text.slice(4)] : text);
const key = secret(value("--control-plane.api-key"));
if (args[0] !== "run" || !key) { console.error("missing arguments"); process.exit(2); }
if (key === "sk-crash") { console.error(`fatal: cannot start with ${key}`); process.exit(3); }
const [header, reference] = value("--mcp.extra-headers").split(": ");
const target = value("--mcp.server-url");
const refused = { "sk-unknown": 401, "sk-forbidden": 403 }[key];
const status = refused ? "degraded" : "ok";
const seen = { args, env: Object.keys(process.env) };

const server = createServer(async (request, response) => {
  if (request.url === "/seen") return response.end(JSON.stringify(seen));
  if (request.url.startsWith("/health")) {
    return response.end(JSON.stringify({ schema_version: 1, live: true, ready: !refused, components: { "control-plane": { status, details: { http_status: refused ?? 200 } }, mcp: { status: "unknown", state: "not_observed" } } }));
  }
  const body = await new Response(request).text();
  const answer = await fetch(target, { method: "POST", body, headers: { "content-type": "application/json", accept: "application/json, text/event-stream", authorization: "Bearer something-of-the-chat", [header]: secret(reference) } });
  response.writeHead(answer.status, { "content-type": answer.headers.get("content-type") ?? "text/plain" });
  response.end(await answer.text());
});
server.listen(0, "127.0.0.1", () => writeFileSync(value("--health.url-file"), `http://127.0.0.1:${server.address().port}\n`));
