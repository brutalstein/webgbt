"use strict";
// Everything shown here may come from a model or a file, so text only ever
// enters the page through textContent.

const WORDS = {
  en: {
    waiting: "Waiting for you", nothing: "Nothing is waiting.",
    relay: "Copy and paste with any chat", relayHint: "For chats that cannot connect directly. Nothing reaches the chat until you paste it there.",
    copyPrimer: "1. Copy the starting message", pasteLabel: "2. Paste the chat's answer here", check: "Check the request", rerun: "Run it again",
    copyResult: "3. Copy the result for the chat", copied: "Copied", resultFor: "Result",
    plan: "Progress", access: "Access", activity: "Recent", pause: "Stop everything", resume: "Allow requests again",
    ready: "Ready", paused: "Stopped. Every request is refused.", lost: "WebGBT is not answering. Is its window still open?",
    signin: "Open this page from the WebGBT window: press Enter there to get a new link.",
    once: "Allow once", deny: "Decline", sessionRead: "Allow reading this folder until I close WebGBT",
    sessionWrite: "Allow all edits in this folder until I close WebGBT", sessionCommand: "Allow exactly this command until I close WebGBT",
    sessionCommandNote: "Commands such as tests also run code that the chat has just written.",
    from: "from", noFolders: "No folder is opened yet.", readOnly: "read only", canEdit: "edits", canRun: "commands", revoke: "Take back", undo: "Undo", cancel: "Stop",
    folders: "Folders", grants: "Allowed for now", open: "open", of: "of", undoFailed: "Not undone: ",
    awaiting_approval: "waiting", running: "running", ok: "done", error: "failed", denied: "declined", cancelled: "stopped", expired: "expired",
  },
  tr: {
    waiting: "Onayını bekleyenler", nothing: "Bekleyen bir istek yok.",
    relay: "Herhangi bir sohbetle kopyala yapıştır", relayHint: "Doğrudan bağlanamayan sohbetler için. Sen yapıştırana kadar sohbete hiçbir şey gitmez.",
    copyPrimer: "1. Başlangıç mesajını kopyala", pasteLabel: "2. Sohbetin cevabını buraya yapıştır", check: "İsteği kontrol et", rerun: "Yeniden çalıştır",
    copyResult: "3. Sonucu sohbet için kopyala", copied: "Kopyalandı", resultFor: "Sonuç",
    plan: "İlerleme", access: "Erişim", activity: "Son işlemler", pause: "Her şeyi durdur", resume: "İsteklere yeniden izin ver",
    ready: "Hazır", paused: "Durduruldu. Gelen her istek reddediliyor.", lost: "WebGBT cevap vermiyor. Penceresi hâlâ açık mı?",
    signin: "Bu sayfayı WebGBT penceresinden aç: orada Enter'a basınca yeni bir bağlantı gelir.",
    once: "Bir kez izin ver", deny: "Reddet", sessionRead: "WebGBT kapanana kadar bu klasörü okumasına izin ver",
    sessionWrite: "WebGBT kapanana kadar bu klasördeki düzenlemelere izin ver", sessionCommand: "WebGBT kapanana kadar tam olarak bu komuta izin ver",
    sessionCommandNote: "Test gibi komutlar, sohbetin az önce yazdığı kodu da çalıştırır.",
    from: "isteyen:", noFolders: "Henüz açılmış bir klasör yok.", readOnly: "yalnızca okuma", canEdit: "düzenleme", canRun: "komut", revoke: "Geri al", undo: "Geri al", cancel: "Durdur",
    folders: "Klasörler", grants: "Şimdilik izin verilenler", open: "açık", of: "/", undoFailed: "Geri alınamadı: ",
    awaiting_approval: "bekliyor", running: "çalışıyor", ok: "bitti", error: "hata", denied: "reddedildi", cancelled: "durduruldu", expired: "süresi doldu",
  },
};
const language = (navigator.language || "en").toLowerCase().startsWith("tr") ? "tr" : "en";
const t = (key) => WORDS[language][key] || key;
const $ = (id) => document.getElementById(id);

function make(tag, { text, kind, click, ...rest } = {}, ...children) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  if (kind) node.className = kind;
  if (click) node.addEventListener("click", click);
  Object.assign(node, rest);
  node.append(...children);
  return node;
}
const button = (text, click, kind = "") => make("button", { text, click, kind, type: "button" });

// ---- talking to WebGBT ----

let session = sessionStorage.getItem("session") || "";

async function api(path, body) {
  const options = { headers: { "x-webgbt-console": session } };
  if (body) {
    options.method = "POST";
    options.headers["content-type"] = "application/json";
    options.body = JSON.stringify(body);
  }
  const response = await fetch(path, options);
  if (!response.ok) throw Object.assign(new Error(await response.text()), { status: response.status });
  return response.json();
}

function notice(text) {
  $("notice").textContent = text || "";
  $("notice").hidden = !text;
}

async function signIn() {
  const code = new URLSearchParams(location.hash.slice(1)).get("code");
  if (code) {
    history.replaceState(null, "", "/");
    try {
      session = (await api("/api/session", { code })).session;
      sessionStorage.setItem("session", session);
    } catch { /* the old session may still be good */ }
  }
}

// ---- requests ----

const cards = new Map();

function diffLines(text) {
  const pre = make("pre");
  for (const line of text.replace(/\n$/, "").split("\n")) {
    const kind = line.startsWith("+") && !line.startsWith("+++") ? "add" : line.startsWith("-") && !line.startsWith("---") ? "del" : "";
    pre.append(make("span", { text: line, kind }));
  }
  return pre;
}

async function decide(id, decision) {
  const card = cards.get(id);
  card?.querySelectorAll("button").forEach((b) => { b.disabled = true; });
  try {
    await api("/api/decide", { id, decision });
  } catch (error) {
    notice(error.message);
  }
}

function requestCard(op) {
  const card = make("article", { kind: "request" }, make("h3", { text: op.summary }), make("p", { kind: "quiet", text: `${t("from")} ${op.connection}` }));
  if (op.preview) card.append(op.capability === "write" ? diffLines(op.preview) : make("pre", { text: op.preview }));
  for (const warning of op.warnings) card.append(make("p", { kind: "warning", text: `⚠ ${warning}` }));
  const row = make("div", { kind: "row" }, button(t("once"), () => decide(op.id, "once"), "primary"), button(t("deny"), () => decide(op.id, "deny")));
  if (op.can_allow_session) {
    const words = { read: "sessionRead", write: "sessionWrite", command: "sessionCommand" }[op.capability];
    row.append(button(t(words), () => decide(op.id, "session")));
  }
  card.append(row);
  if (op.can_allow_session && op.capability === "command") card.append(make("p", { kind: "quiet", text: t("sessionCommandNote") }));
  return card;
}

function showWaiting(operations) {
  const waiting = operations.filter((op) => op.status === "awaiting_approval");
  document.title = waiting.length ? `(${waiting.length}) WebGBT` : "WebGBT";
  const ids = new Set(waiting.map((op) => op.id));
  for (const [id, card] of cards) if (!ids.has(id)) { card.remove(); cards.delete(id); }
  // Cards stay where they are, so a new one cannot slide under the pointer.
  for (const op of waiting) {
    if (!cards.has(op.id)) {
      cards.set(op.id, requestCard(op));
      $("waiting").append(cards.get(op.id));
    }
  }
  let empty = $("waiting").querySelector(".quiet.empty");
  if (!waiting.length && !empty) $("waiting").append(make("p", { kind: "quiet empty", text: t("nothing") }));
  if (waiting.length) empty?.remove();
}

function showActivity(operations, undoable) {
  const list = operations.filter((op) => op.status !== "awaiting_approval").reverse().slice(0, 25);
  $("activity").replaceChildren(...list.map((op) => {
    const time = new Date(op.created_ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    const item = make("li", {}, make("span", { kind: "grow", text: op.summary }, make("small", { text: `${time} · ${op.connection}` })), make("span", { kind: op.status, text: t(op.status) }));
    if (op.status === "running") item.append(button(t("cancel"), () => api("/api/cancel", { id: op.id }), "small"));
    if (undoable.includes(op.id)) {
      item.append(button(t("undo"), () => api("/api/undo", { id: op.id }).catch((e) => notice(t("undoFailed") + e.message)), "small"));
    }
    return item;
  }));
}

function showAccess(state) {
  const folders = state.folders.map((f) => {
    const can = [f.write && t("canEdit"), f.commands && t("canRun")].filter(Boolean).join(", ") || t("readOnly");
    return make("li", {}, make("span", { kind: "grow", text: f.name }, make("small", { text: f.path })), make("span", { kind: "quiet", text: can }));
  });
  const grants = state.grants.map((g) =>
    make("li", {}, make("span", { kind: "grow", text: g.description }, make("small", { text: g.connection })), button(t("revoke"), () => api("/api/revoke", { id: g.id }), "small")));
  const box = $("access");
  box.replaceChildren(folders.length ? make("ul", {}, ...folders) : make("p", { kind: "quiet", text: t("noFolders") }));
  if (grants.length) box.append(make("h2", { text: t("grants") }), make("ul", {}, ...grants));
}

const MARKS = { todo: "○", doing: "◐", done: "✓", dropped: "–" };

function showPlans(plans) {
  $("planSection").hidden = !plans.length;
  $("plans").replaceChildren(...plans.map(({ folder, plan }) => {
    const closed = plan.items.filter((i) => i.state === "done" || i.state === "dropped").length;
    const items = plan.items.map((i) =>
      make("li", { kind: i.state }, make("span", { text: MARKS[i.state] }), make("span", { kind: "grow", text: i.text }, ...(i.evidence ? [make("small", { text: (i.checked ? "✓ " : "") + i.evidence })] : []))));
    return make("div", {}, make("p", { text: `${folder}: ${plan.goal} (${closed} ${t("of")} ${plan.items.length})` }), make("progress", { max: plan.items.length || 1, value: closed }), make("ul", {}, ...items));
  }));
}

// ---- relay ----

let batch = [];

async function copy(text, target) {
  await navigator.clipboard.writeText(text);
  const before = target.textContent;
  target.textContent = t("copied");
  setTimeout(() => { target.textContent = before; }, 1500);
}

function relayProblem(text) {
  $("relayProblem").textContent = text || "";
  $("relayProblem").hidden = !text;
}

async function submitRelay(rerun) {
  relayProblem();
  $("rerun").hidden = true;
  try {
    batch = (await api("/api/relay", { text: $("paste").value, rerun })).items;
    $("rerun").hidden = !batch.some((item) => item.text && item.operation);
    showRelay();
    if (!rerun) $("waiting").scrollIntoView({ block: "nearest" });
  } catch (error) {
    batch = [];
    showRelay();
    relayProblem(error.message);
  }
}

async function refreshRelay() {
  let changed = false;
  for (const item of batch) {
    if (item.text || !item.operation) continue;
    const now = await api("/api/result", { id: item.id, operation: item.operation });
    changed ||= now.status !== item.status || Boolean(now.text);
    Object.assign(item, now);
  }
  if (changed) showRelay();
}

function showRelay() {
  const box = $("relayResult");
  box.replaceChildren();
  if (!batch.length) return;
  if (batch.every((item) => item.text)) {
    const all = batch.map((item) => item.text).join("\n");
    const copyButton = button(t("copyResult"), () => copy(all, copyButton), "primary");
    box.append(make("pre", { text: all }), make("div", { kind: "row" }, copyButton));
  } else {
    box.append(make("ul", {}, ...batch.map((item) => make("li", {}, make("span", { kind: "grow", text: `${t("resultFor")} ${item.id}` }), make("span", { kind: item.status, text: t(item.status) })))));
  }
}

// ---- start ----

function show(state) {
  $("main").hidden = false;
  $("pause").hidden = false;
  $("pause").textContent = state.paused ? t("resume") : t("pause");
  $("pause").onclick = () => api("/api/pause", { paused: !state.paused });
  $("state").textContent = state.paused ? t("paused") : `${t("ready")} · ${state.version}`;
  showWaiting(state.operations);
  showActivity(state.operations, state.undoable);
  showAccess(state);
  showPlans(state.plans);
}

async function follow() {
  let since;
  for (;;) {
    try {
      const state = await api(since === undefined ? "/api/state" : `/api/state?since=${since}`);
      if (since === undefined) notice();
      since = state.revision;
      show(state);
      await refreshRelay();
    } catch (error) {
      since = undefined;
      if (error.status === 401) {
        $("main").hidden = true;
        $("pause").hidden = true;
        $("state").textContent = "";
        notice(t("signin"));
        return;
      }
      notice(t("lost"));
      await new Promise((resolve) => setTimeout(resolve, 2000));
    }
  }
}

document.documentElement.lang = language;
document.querySelectorAll("[data-t]").forEach((node) => { node.textContent = t(node.dataset.t); });
$("primer").addEventListener("click", async (event) => copy((await api("/api/primer")).text, event.target));
$("check").addEventListener("click", () => submitRelay(false));
$("rerun").addEventListener("click", () => submitRelay(true));
window.addEventListener("hashchange", () => signIn().then(() => location.reload()));
signIn().then(follow);
