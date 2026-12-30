// The copy-and-paste lane through the console API that its page uses. A scripted
// message stands in for the chat's answer.
import assert from "node:assert/strict";
import { appendFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, describe, test } from "node:test";
import { start } from "./helpers.mjs";

const block = (id, tool, args) => "```webgbt\n" + JSON.stringify({ v: 1, id, tool, args }) + "\n```";

describe("relay", () => {
  let w;
  before(async () => { w = await start({ connections: [] }); });
  after(() => w.stop());
  const paste = (text, rerun = false) => w.api("/api/relay", { text, rerun });
  const result = async ({ id, operation }) => {
    for (;;) {
      const now = await w.api("/api/result", { id, operation });
      if (now.text) return now;
      await new Promise((done) => setTimeout(done, 20));
    }
  };

  test("the starting message explains the tools in little text", async () => {
    const { text } = await w.api("/api/primer");
    assert.match(text, /read_file\(/);
    assert.match(text, /Folders I opened: demo/);
    assert.ok(text.length < 3500, `${text.length} characters`);
  });

  test("a request in a chat's answer is read, approved and answered", async () => {
    const { items } = await paste(`I will look at the notes.\n\n${block("1", "read_file", { path: "demo/notes.txt" })}\n`);
    assert.equal(items[0].status, "awaiting_approval");
    assert.equal(items[0].text, null);
    const card = await w.answer("once");
    assert.equal(card.connection, "relay");
    assert.equal(card.can_allow_session, false, "each relay request is approved by itself");
    assert.match((await result(items[0])).text, /^```webgbt-result\n\{.*"status":"ok".*\}\n```\n```text\nThe launch code is PINEAPPLE-42/s);
  });

  test("the same block gives the same answer until asked to run again", async () => {
    const text = block("same", "read_file", { path: "demo/notes.txt" });
    const first = (await paste(text)).items[0];
    await w.answer("once");
    await result(first);
    appendFileSync(join(w.project, "notes.txt"), "added later\n");
    const second = (await paste(text)).items[0];
    assert.equal(second.operation, first.operation);
    assert.doesNotMatch(second.text, /added later/);
    const third = (await paste(text, true)).items[0];
    await w.answer("once");
    assert.match((await result(third)).text, /added later/);
  });

  test("text without a request, and a request WebGBT does not know, are explained", async () => {
    await assert.rejects(paste("hello"), /400.*No WebGBT request/);
    assert.match((await paste(block("2", "format_disk", {}))).items[0].text, /no tool called/);
    assert.match((await paste(block("3", "read_file", { path: "demo/.env" }))).items[0].text, /usually holds secrets/);
  });

  test("stopping everything refuses new requests until it is lifted", async () => {
    await w.api("/api/pause", { paused: true });
    assert.match((await paste(block("4", "list_dir", {}))).items[0].text, /paused/);
    await w.api("/api/pause", { paused: false });
    assert.match((await result((await paste(block("5", "list_dir", {}))).items[0])).text, /demo\/ {2}\(read, edit, run commands\)/);
  });
});
