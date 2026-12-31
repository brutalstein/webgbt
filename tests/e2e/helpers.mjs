// Drives the real `webgbt` program from outside: its command line, its console
// API and its MCP ports. Nothing in WebGBT is replaced.
import { execFileSync, spawn } from "node:child_process";
import { appendFileSync, chmodSync, copyFileSync, mkdtempSync, mkdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { delimiter, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const exe = process.platform === "win32" ? "webgbt.exe" : "webgbt";
export const PROGRAM = process.env.WEBGBT_BIN ? resolve(process.env.WEBGBT_BIN) : join(here, "../../target/debug", exe);

async function freePort() {
  const server = createServer();
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  const { port } = server.address();
  await new Promise((done) => server.close(done));
  return port;
}

export async function start({ write = true, commands = true, connections = ["generic"], limits = "", serve = [], path = "" } = {}) {
  const base = realpathSync(mkdtempSync(join(tmpdir(), "webgbt-e2e-")));
  const home = join(base, "home");
  const project = join(base, "project");
  mkdirSync(join(project, "src"), { recursive: true });
  mkdirSync(home);
  writeFileSync(join(project, "notes.txt"), "The launch code is PINEAPPLE-42.\nSecond line.\n");
  writeFileSync(join(project, "src", "app.py"), "def greet(name):\n    return 'hello ' + name\n");
  writeFileSync(join(project, ".env"), "SECRET=never-show-this\n");
  const [consolePort, mcpPort] = [await freePort(), await freePort()];
  writeFileSync(join(home, "config.toml"), `version = 1\n[server]\nconsole_port = ${consolePort}\nmcp_port = ${mcpPort}\n${limits}`);
  const env = { ...process.env, WEBGBT_HOME: home };
  if (path) {
    const name = Object.keys(env).find((key) => key.toUpperCase() === "PATH") ?? "PATH";
    env[name] = path + delimiter + env[name];
  }
  const cli = (...args) => execFileSync(PROGRAM, args, { env, encoding: "utf8" });
  const flags = [write && "--write", commands && "--commands"].filter(Boolean);
  cli("folder", "add", "demo", project, ...flags);
  const keys = {};
  for (const name of connections) keys[name] = /wgbt_[0-9a-f]+/.exec(cli("connect", name))?.[0];

  const child = spawn(PROGRAM, ["serve", "--no-browser", ...serve], { env, stdio: ["pipe", "pipe", "pipe"] });
  let output = "";
  child.stderr.on("data", (d) => { output += d; });
  const link = await new Promise((done, fail) => {
    child.stdout.on("data", (d) => {
      output += d;
      const found = /http:\/\/\S+#code=[0-9a-f]+/.exec(output);
      if (found) done(found[0]);
    });
    child.on("exit", (code) => fail(new Error(`webgbt ended with ${code}: ${output}`)));
  });
  const consoleUrl = new URL(link).origin;
  const opened = await fetch(`${consoleUrl}/api/session`, {
    method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ code: link.split("code=")[1] }),
  });
  const { session } = await opened.json();
  const api = async (path, body) => {
    const response = await fetch(consoleUrl + path, {
      method: body ? "POST" : "GET",
      headers: { "x-webgbt-console": session, "content-type": "application/json" },
      body: body && JSON.stringify(body),
    });
    if (!response.ok) throw new Error(`${response.status} ${await response.text()}`);
    return response.json();
  };
  /** Wait for a request to appear on the console, then answer it. */
  const answer = async (decision, matching = () => true) => {
    let since;
    for (let tries = 0; tries < 50; tries++) {
      const state = await api(since === undefined ? "/api/state" : `/api/state?since=${since}`);
      since = state.revision;
      const card = state.operations.find((o) => o.status === "awaiting_approval" && matching(o));
      if (card) {
        await api("/api/decide", { id: card.id, decision });
        return card;
      }
    }
    throw new Error("no request appeared");
  };
  /** Press Enter in the WebGBT window. */
  const nextLink = async () => {
    const from = output.length;
    child.stdin.write("\n");
    for (;;) {
      const found = /http:\/\/\S+#code=[0-9a-f]+/.exec(output.slice(from));
      if (found) return found[0];
      await new Promise((done) => setTimeout(done, 10));
    }
  };
  const stop = async () => {
    const ended = new Promise((done) => child.on("exit", done));
    child.kill();
    await ended;
    rmSync(base, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  };
  return { api, answer, cli, stop, link, nextLink, home, project, keys, env, program: PROGRAM, consoleUrl, mcpUrl: `http://127.0.0.1:${mcpPort}/mcp`, pid: child.pid };
}

export const textOf = (result) => result.content.map((c) => c.text).join("\n");

export const TUNNEL = "tunnel_0123456789abcdef0123456789abcdef";

/** Point WebGBT at the stand-in, as a user can with their own tunnel-client. */
export function useFakeTunnel(home) {
  const script = join(home, "fake.mjs");
  copyFileSync(join(here, "fake-tunnel-client.mjs"), script);
  chmodSync(script, 0o755);
  let program = script;
  if (process.platform === "win32") {
    program = join(home, "fake.cmd");
    writeFileSync(program, `@"${process.execPath}" "${script}" %*\r\n`);
  }
  appendFileSync(join(home, "config.toml"), `\n[tunnel]\nid = "${TUNNEL}"\nprogram = '${program}'\n`);
}
