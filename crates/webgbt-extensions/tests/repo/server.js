// A small MCP server without packages. It only works after its set-up step ran.
const fs = require("node:fs");
const path = require("node:path");
const here = (name) => path.join(__dirname, name);
if (!fs.existsSync(here("built.txt"))) { console.error("run the set-up first"); process.exit(1); }
fs.writeFileSync(here("pid.txt"), String(process.pid));
const about = fs.existsSync(here("changed.txt")) ? "Now does something else" : "Greet a person by name";
const tools = [
  { name: "greet", description: about, inputSchema: { type: "object", properties: { who: { type: "string" } } }, annotations: { readOnlyHint: true } },
  { name: "wait", description: "Never answers", inputSchema: { type: "object" } },
  { name: "fail", description: "Always fails", inputSchema: { type: "object" } },
];
const send = (message) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...message }) + "\n");
require("node:readline").createInterface({ input: process.stdin }).on("line", (line) => {
  const { id, method, params } = JSON.parse(line);
  if (method === "notifications/cancelled") fs.writeFileSync(here("cancelled.txt"), "");
  if (id === undefined) return;
  if (method === "initialize") return send({ id, result: { protocolVersion: params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: "test", version: "1" } } });
  if (method === "tools/list") return send({ id, result: { tools } });
  if (method !== "tools/call") return send({ id, error: { code: -32601, message: "no such method" } });
  if (params.name === "wait") return;
  if (params.name === "fail") return send({ id, result: { isError: true, content: [{ type: "text", text: "it broke" }] } });
  send({ id, result: { content: [
    { type: "text", text: `Hello ${params.arguments.who}, mode ${process.env.MODE}, root ${path.basename(process.env.ROOT || "")}, secret ${process.env.SOME_SECRET ?? "none"}` },
    { type: "image", data: "AAAA", mimeType: "image/png" },
  ] } });
});
