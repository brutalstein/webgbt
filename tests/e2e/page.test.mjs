// The console page's own code against a real WebGBT, in a simulated page
// (jsdom). It checks behaviour and escaping, not how a browser draws it.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, describe, test } from "node:test";
import { JSDOM } from "jsdom";
import { start, TUNNEL, useFakeTunnel } from "./helpers.mjs";

const web = join(import.meta.dirname, "../../crates/webgbt-gateway/web");

async function openPage(link, language = "en-US") {
  const url = new URL(link);
  const dom = new JSDOM(readFileSync(join(web, "index.html"), "utf8"), { url: link, runScripts: "outside-only", pretendToBeVisual: true });
  const { window } = dom;
  const copied = [];
  Object.defineProperty(window.navigator, "language", { value: language });
  Object.defineProperty(window.navigator, "clipboard", { value: { writeText: async (text) => { copied.push(text); } } });
  const stopped = new AbortController();
  window.fetch = (path, options) => fetch(new URL(path, url.origin), { ...options, signal: stopped.signal });
  window.Element.prototype.scrollIntoView = () => {};
  window.eval(readFileSync(join(web, "app.js"), "utf8"));
  const find = async (what, look) => {
    for (let i = 0; i < 300; i++) {
      const found = look();
      if (found) return found;
      await new Promise((done) => setTimeout(done, 20));
    }
    throw new Error(`the page never showed ${what}: ${window.document.body.textContent.slice(0, 600)}`);
  };
  const buttonNamed = (text) => find(`a button "${text}"`, () =>
    [...window.document.querySelectorAll("button")].find((b) => b.textContent === text && !b.closest("[hidden]") && !b.hidden));
  return { window, document: window.document, copied, find, buttonNamed, close: () => { stopped.abort(); window.close(); } };
}

describe("the console page", () => {
  let w, page;
  before(async () => {
    w = await start({ connections: [] });
    useFakeTunnel(w.home);
    page = await openPage(await w.nextLink());
  });
  after(async () => { page.close(); await w.stop(); });

  const paste = async (request) => {
    page.document.getElementById("paste").value = "```webgbt\n" + JSON.stringify({ v: 1, ...request }) + "\n```";
    (await page.buttonNamed("Check the request")).click();
  };

  test("full access is explained before it is given, and ends with one press", async () => {
    const banner = page.document.getElementById("full");
    await page.find("the folder", () => page.document.getElementById("access").textContent.includes("demo"));
    assert.equal(banner.hidden, true);
    assert.match(page.document.getElementById("access").textContent, /make it run a command/);
    (await page.buttonNamed("Give full access")).click();
    await page.find("the banner", () => !banner.hidden && /nothing asks/.test(banner.textContent));
    (await page.buttonNamed("Ask me again")).click();
    await page.find("the end of it", () => banner.hidden);
  });

  test("following the clipboard replaces pasting by hand until it is switched off", async () => {
    const byHand = page.document.getElementById("byHand");
    (await page.buttonNamed("Follow the clipboard")).click();
    await page.find("the clipboard's state", () => byHand.hidden && page.document.getElementById("clipboard").textContent.length > 20);
    (await page.buttonNamed("Do it by hand")).click();
    await page.find("the box to paste in", () => !byHand.hidden);
  });

  test("reads a file from pasted text to copied result", async () => {
    await page.find("the folder", () => page.document.getElementById("access").textContent.includes("demo"));
    (await page.buttonNamed("1. Copy the starting message")).click();
    await page.find("the copied message", () => page.copied.at(-1)?.includes("```webgbt"));
    await paste({ id: "1", tool: "read_file", args: { path: "demo/notes.txt" } });
    (await page.buttonNamed("Allow once")).click();
    (await page.buttonNamed("3. Copy the result for the chat")).click();
    await page.find("the copied result", () => page.copied.at(-1)?.includes("PINEAPPLE-42"));
    assert.equal(page.window.location.hash, "", "the code does not stay in the address");
  });

  test("an edit shows its diff, can be allowed and undone", async () => {
    await paste({ id: "2", tool: "edit_files", args: { edits: [{ path: "demo/notes.txt", old_text: "Second", new_text: "<img src=x onerror=alert(1)>" }] } });
    const card = await page.find("the diff", () => page.document.querySelector(".request pre .add"));
    assert.equal(card.textContent, "+<img src=x onerror=alert(1)> line.");
    assert.equal(page.document.querySelector("img"), null, "text from a chat never becomes part of the page");
    (await page.buttonNamed("Allow once")).click();
    (await page.buttonNamed("Undo")).click();
    await page.find("the old text", () => readFileSync(join(w.project, "notes.txt"), "utf8").includes("Second line."));
  });

  test("ChatGPT is connected from the page, and the form survives a refresh while typing", async () => {
    const id = await page.find("the form", () => page.document.getElementById("tunnelId"));
    id.value = TUNNEL;
    await w.api("/api/pause", { paused: true });
    await w.api("/api/pause", { paused: false });
    await page.find("the refresh", () => page.document.getElementById("state").textContent.startsWith("Ready"));
    assert.equal(page.document.getElementById("tunnelId"), id);
    (await page.buttonNamed("Connect")).click();
    await page.find("the problem", () => page.document.querySelector("#chatgpt .problem").textContent.includes("key is missing"));
    page.document.getElementById("tunnelKey").value = "sk-good";
    (await page.buttonNamed("Connect")).click();
    await page.find("the open tunnel", () => page.document.querySelector("#chatgpt .ok"));
    assert.ok(page.document.querySelector("#chatgpt").textContent.includes("No authentication"));
    for (const link of page.document.querySelectorAll("#chatgpt a")) assert.match(link.href, /^https:\/\/(platform\.openai\.com|chatgpt\.com)\//);
    (await page.buttonNamed("Disconnect")).click();
    await page.find("the form again", () => page.document.querySelector("#chatgpt .hint"));
  });

  test("extensions are switched on, used through MCP and removed from the page", async () => {
    (await page.buttonNamed("Allow extensions")).click();
    await page.buttonNamed("Switch off");
    const w2 = w.api("/api/relay", { text: "```webgbt\n" + JSON.stringify({ v: 1, id: "x", tool: "enable_extension", args: { name: "mine", servers: [{ program: "node", args: [join(import.meta.dirname, "small-server.mjs")] }] } }) + "\n```" });
    await w2;
    const card = await w.answer("once", (o) => o.tool === "enable_extension");
    assert.equal(card.capability, "enable_extension");
    await page.find("the extension", () => page.document.getElementById("extensions").textContent.includes("1 tools"));
    (await page.buttonNamed("Remove")).click();
    await page.find("an empty list", () => page.document.getElementById("extensions").textContent.includes("Nothing is installed"));
    (await page.buttonNamed("Switch off")).click();
    await page.buttonNamed("Allow extensions");
  });

  test("a command shows its warning, and declining it runs nothing", async () => {
    await paste({ id: "3", tool: "run_command", args: { cwd: "demo", program: "node", args: ["-e", "require('fs').writeFileSync('x','')"] } });
    await page.find("the warnings", () => page.document.querySelectorAll(".request .warning").length === 2);
    (await page.buttonNamed("Decline")).click();
    await page.find("the outcome", () => page.document.querySelector("#activity .denied"));
  });

  test("a wrong message is explained, and stopping everything shows", async () => {
    page.document.getElementById("paste").value = "hello";
    (await page.buttonNamed("Check the request")).click();
    await page.find("the problem", () => page.document.getElementById("relayProblem").textContent.includes("No WebGBT request"));
    (await page.buttonNamed("Stop everything")).click();
    await page.find("the stopped state", () => page.document.getElementById("state").textContent.startsWith("Stopped"));
    (await page.buttonNamed("Allow requests again")).click();
  });

  test("speaks Turkish, and every word exists in both languages", async () => {
    const turkish = await openPage(await w.nextLink(), "tr-TR");
    await turkish.buttonNamed("İsteği kontrol et");
    assert.equal(turkish.document.documentElement.lang, "tr");
    const source = readFileSync(join(web, "app.js"), "utf8");
    const words = Function(`return ${source.match(/^const WORDS = (\{.*?^\});/ms)[1]}`)();
    assert.deepEqual(Object.keys(words.tr), Object.keys(words.en));
    turkish.close();
  });

  test("a used link says how to get a new one", async () => {
    const stale = await openPage(w.link);
    await stale.find("the advice", () => !stale.document.getElementById("notice").hidden);
    assert.equal(stale.document.getElementById("main").hidden, true);
    stale.close();
  });
});
