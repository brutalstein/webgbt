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
    allCommands: "Allow every command in this folder until I close WebGBT",
    allCommandsNote: "Every command then runs with your own rights, without asking. Choose this only for a project you trust.",
    notify: "Notify me", notifyTitle: "WebGBT needs your answer",
    connectChatgpt: "Connect ChatGPT",
    chatgptHint: "Do this once. After that, ChatGPT uses your folders directly, through OpenAI's own tunnel. No port is opened on this computer.",
    openTunnels: "Open the tunnels page", tunnelStep: "Press Create tunnel and name it WebGBT. Under Workspace IDs, add your ChatGPT workspace (its ID is in ChatGPT under Workspace settings, General). Paste the new tunnel's ID here:",
    openKeys: "Open the API keys page", keyStep: "Create a key of the type Restricted, with only Tunnels: Read and Use. Paste it here:",
    tunnelId: "Tunnel ID", tunnelKey: "OpenAI key",
    connect: "Connect", connectNote: "To do this, WebGBT downloads OpenAI's tunnel-client (about 10 MB), checks that it is the published file, and runs it. The key stays on this computer. What you allow is sent to ChatGPT.",
    tunnelDownloading: "Getting OpenAI's tunnel-client…", tunnelStarting: "Connecting to OpenAI…", tunnelConnected: "The tunnel to ChatGPT is open.",
    refused401: "OpenAI does not accept this key. Create a new one.", refused403: "This key may not use the tunnel. It needs Tunnels: Read and Use, in the same organization as the tunnel.",
    refused404: "OpenAI does not know this tunnel. Check its ID and organization.", tunnelRetry: "It is tried again by itself.",
    addPlugin: "Add WebGBT to ChatGPT, once", openPlugins: "Open ChatGPT's plugins page",
    plugin1: "Press +, then Add custom MCP server. Name it WebGBT.", plugin2: "Connection: Tunnel. Choose your tunnel, or paste its ID.",
    plugin3: "Authentication: No authentication. The key of this computer already protects it.", plugin4: "Tick the risk notice, press Create as a plugin, then install it.",
    plugin5: "In a new chat, type @ and choose WebGBT, then write what you want.", copyId: "Copy the tunnel ID", disconnect: "Disconnect", change: "Change the tunnel or key",
    extensions: "Extensions", extensionsHint: "Let a chat install MCP servers, skills and plugins from a repository you name. Every download and every program asks you first. Programs made by others run with your own rights.",
    turnOn: "Allow extensions", turnOff: "Switch off", noExtensions: "Nothing is installed. Ask the chat, for example: install the skills of github.com/owner/repo.", refreshTools: "If ChatGPT does not see the new tools, press Refresh in the plugin's settings.",
    notEnabled: "not enabled", tools: "tools", skills: "skills", remove: "Remove", byHand: "added by hand", sessionTool: "Allow this tool until I close WebGBT",
    clipOn: "Follow the clipboard", clipOff: "Do it by hand",
    clipHint: "Fewer steps: press the copy button on the chat's block, wait a moment, and paste the result into the chat. WebGBT then looks at your clipboard and takes only blocks with this computer's code. Copy the starting message again after you switch this on.",
    clip_waiting: "Following the clipboard. Copy the chat's block.", clip_working: "Working on the request…", clip_ready: "The result is on your clipboard. Paste it into the chat.",
    clip_kept: "You copied something else meanwhile, so the result waits here.", clip_nocode: "This block has no code. Ask the chat to add the code from the starting message, or paste the starting message again.",
    clip_unavailable: "This system has no clipboard that WebGBT can use.", clip_off: "",
    fullAccess: "Full access", fullOn: "Full access is on. Every folder is open and nothing asks.", fullOff: "Ask me again",
    fullHint: "Every folder on this computer becomes open, and commands and edits run without asking, until you switch it off. Text that the chat reads, such as a web page, could then make it run a command. Everyone who can use your connection can do the same, so do not share the plugin with your ChatGPT workspace. Use this only on your own computer.",
    fullTurnOn: "Give full access",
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
    allCommands: "WebGBT kapanana kadar bu klasördeki her komuta izin ver",
    allCommandsNote: "Bundan sonra her komut sormadan, senin yetkilerinle çalışır. Yalnızca güvendiğin bir projede seç.",
    notify: "Bana bildir", notifyTitle: "WebGBT cevabını bekliyor",
    connectChatgpt: "ChatGPT'yi bağla",
    chatgptHint: "Bunu bir kez yaparsın. Sonra ChatGPT klasörlerini doğrudan, OpenAI'ın kendi tüneli üzerinden kullanır. Bu bilgisayarda dışarıya kapı açılmaz.",
    openTunnels: "Tünel sayfasını aç", tunnelStep: "Create tunnel'a bas ve adına WebGBT yaz. Workspace IDs alanına ChatGPT çalışma alanını ekle (kimliği ChatGPT'de Workspace settings, General altında). Oluşan tünelin kimliğini buraya yapıştır:",
    openKeys: "API anahtarları sayfasını aç", keyStep: "Türü Restricted olan bir anahtar oluştur ve yalnızca Tunnels: Read ve Use izinlerini ver. Buraya yapıştır:",
    tunnelId: "Tünel kimliği", tunnelKey: "OpenAI anahtarı",
    connect: "Bağlan", connectNote: "WebGBT bunun için OpenAI'ın tunnel-client programını indirir (yaklaşık 10 MB), yayımlanan dosya olduğunu denetler ve çalıştırır. Anahtar bu bilgisayarda kalır. İzin verdiğin içerik ChatGPT'ye gider.",
    tunnelDownloading: "OpenAI'ın tunnel-client programı alınıyor…", tunnelStarting: "OpenAI'a bağlanıyor…", tunnelConnected: "ChatGPT tüneli açık.",
    refused401: "OpenAI bu anahtarı kabul etmiyor. Yeni bir anahtar oluştur.", refused403: "Bu anahtar tüneli kullanamıyor. Tünelle aynı kuruluşta, Tunnels: Read ve Use izinleri gerekiyor.",
    refused404: "OpenAI bu tüneli tanımıyor. Kimliğini ve kuruluşunu kontrol et.", tunnelRetry: "Kendiliğinden yeniden deneniyor.",
    addPlugin: "WebGBT'yi ChatGPT'ye bir kez ekle", openPlugins: "ChatGPT eklentiler sayfasını aç",
    plugin1: "+ düğmesine, sonra Add custom MCP server'a bas. Adına WebGBT yaz.", plugin2: "Connection: Tunnel. Tünelini seç ya da kimliğini yapıştır.",
    plugin3: "Authentication: No authentication. Bağlantıyı bu bilgisayarın anahtarı zaten koruyor.", plugin4: "Risk uyarısını işaretle, Create as a plugin'e bas, sonra eklentiyi yükle.",
    plugin5: "Yeni bir sohbette @ yazıp WebGBT'yi seç ve ne istediğini yaz.", copyId: "Tünel kimliğini kopyala", disconnect: "Bağlantıyı kes", change: "Tüneli veya anahtarı değiştir",
    extensions: "Eklentiler", extensionsHint: "Sohbet, adını verdiğin bir depodan MCP sunucusu, beceri ve eklenti kurabilsin. Her indirme ve her program önce sana sorar. Başkalarının programları senin yetkilerinle çalışır.",
    turnOn: "Eklentilere izin ver", turnOff: "Kapat", noExtensions: "Kurulu bir şey yok. Sohbete söyleyebilirsin, örneğin: github.com/sahip/depo içindeki becerileri kur.", refreshTools: "ChatGPT yeni araçları görmezse eklentinin ayarlarında Refresh'e bas.",
    notEnabled: "açık değil", tools: "araç", skills: "beceri", remove: "Kaldır", byHand: "elle eklendi", sessionTool: "WebGBT kapanana kadar bu araca izin ver",
    clipOn: "Panoyu izle", clipOff: "Elle yapacağım",
    clipHint: "Daha az adım: sohbetin kod bloğundaki kopyala düğmesine bas, biraz bekle ve sonucu sohbete yapıştır. WebGBT bunun için panona bakar ve yalnızca bu bilgisayarın kodunu taşıyan blokları alır. Bunu açtıktan sonra başlangıç mesajını yeniden kopyala.",
    clip_waiting: "Pano izleniyor. Sohbetin bloğunu kopyala.", clip_working: "İstek yapılıyor…", clip_ready: "Sonuç panonda. Sohbete yapıştır.",
    clip_kept: "Bu arada başka bir şey kopyaladın, o yüzden sonuç burada bekliyor.", clip_nocode: "Bu blokta kod yok. Sohbetten başlangıç mesajındaki kodu eklemesini iste ya da başlangıç mesajını yeniden yapıştır.",
    clip_unavailable: "Bu sistemde WebGBT'nin kullanabileceği bir pano yok.", clip_off: "",
    fullAccess: "Tam erişim", fullOn: "Tam erişim açık. Bütün klasörler açık ve hiçbir şey sorulmuyor.", fullOff: "Yeniden bana sor",
    fullHint: "Sen kapatana kadar bu bilgisayardaki bütün klasörler açılır, komutlar ve düzenlemeler sormadan çalışır. Sohbetin okuduğu bir metin, örneğin bir web sayfası, ona komut çalıştırtabilir. Bağlantını kullanabilen herkes de aynısını yapabilir, bu yüzden eklentiyi ChatGPT çalışma alanınla paylaşma. Bunu yalnızca kendi bilgisayarında kullan.",
    fullTurnOn: "Tam erişim ver",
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
    const words = { read: "sessionRead", write: "sessionWrite", command: "sessionCommand", extension_tool: "sessionTool" }[op.capability];
    row.append(button(t(words), () => decide(op.id, "session")));
  }
  card.append(row);
  if (op.can_allow_session && op.capability === "command") {
    card.append(make("p", { kind: "quiet", text: t("sessionCommandNote") }));
    card.append(make("div", { kind: "row" }, button(t("allCommands"), () => decide(op.id, "all_commands"))), make("p", { kind: "quiet", text: t("allCommandsNote") }));
  }
  return card;
}

/** The person is usually looking at the chat, not at this page. */
function tell(op, title = t("notifyTitle")) {
  if (typeof Notification === "undefined" || Notification.permission !== "granted" || !document.hidden) return;
  const note = new Notification(title, { body: op.summary, tag: op.id });
  note.onclick = () => { window.focus(); note.close(); };
}

function offerNotifications() {
  $("notify").hidden = typeof Notification === "undefined" || Notification.permission !== "default";
}

function showWaiting(operations) {
  const waiting = operations.filter((op) => op.status === "awaiting_approval");
  document.title = waiting.length ? `(${waiting.length}) WebGBT` : "WebGBT";
  const ids = new Set(waiting.map((op) => op.id));
  for (const [id, card] of cards) if (!ids.has(id)) { card.remove(); cards.delete(id); }
  // Cards stay where they are, so a new one cannot slide under the pointer.
  for (const op of waiting) {
    if (!cards.has(op.id)) {
      tell(op);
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
    const about = make("span", { kind: "grow", text: op.summary }, make("small", { text: `${time} · ${op.connection}` }));
    if (op.output) about.append(make("pre", { kind: "live", text: op.output.trimEnd().split("\n").slice(-6).join("\n") }));
    const item = make("li", {}, about, make("span", { kind: op.status, text: t(op.status) }));
    if (op.status === "running") item.append(button(t("cancel"), () => api("/api/cancel", { id: op.id }), "small"));
    if (undoable.includes(op.id)) {
      item.append(button(t("undo"), () => api("/api/undo", { id: op.id }).catch((e) => notice(t("undoFailed") + e.message)), "small"));
    }
    return item;
  }));
}

function showAccess(state) {
  const wasOpen = Boolean($("access").querySelector("details")?.open);
  const folders = state.folders.map((f) => {
    const can = [f.write && t("canEdit"), f.commands && t("canRun")].filter(Boolean).join(", ") || t("readOnly");
    return make("li", {}, make("span", { kind: "grow", text: f.name }, make("small", { text: f.path })), make("span", { kind: "quiet", text: can }));
  });
  const grants = state.grants.map((g) =>
    make("li", {}, make("span", { kind: "grow", text: g.description }, make("small", { text: g.connection })), button(t("revoke"), () => api("/api/revoke", { id: g.id }), "small")));
  const box = $("access");
  const full = (on) => () => api("/api/full-access", { on }).catch((e) => notice(e.message));
  $("full").hidden = !state.full_access;
  $("full").replaceChildren(make("span", { kind: "grow", text: t("fullOn") }), button(t("fullOff"), full(false)));
  box.replaceChildren(folders.length || state.full_access ? make("ul", {}, ...folders) : make("p", { kind: "quiet", text: t("noFolders") }));
  if (grants.length) box.append(make("h2", { text: t("grants") }), make("ul", {}, ...grants));
  if (!state.full_access) {
    box.append(make("details", { open: wasOpen }, make("summary", { text: t("fullAccess") }), make("p", { kind: "hint", text: t("fullHint") }), make("div", { kind: "row" }, button(t("fullTurnOn"), full(true)))));
  }
}

function showExtensions({ on, installed }, fullAccess) {
  const change = (body) => () => api("/api/extensions", body).catch((e) => notice(e.message));
  const box = $("extensions");
  const list = installed.map((e) => {
    const parts = e.enabled ? `${e.tools} ${t("tools")}, ${e.skills} ${t("skills")}` : t("notEnabled");
    const from = e.source ? `${e.source} · ${e.commit.slice(0, 10)}` : t("byHand");
    return make("li", {}, make("span", { kind: "grow", text: e.name }, make("small", { text: from })), make("span", { kind: "quiet", text: parts }), button(t("remove"), change({ remove: e.name }), "small"));
  });
  box.replaceChildren(make("h2", { text: t("extensions") }));
  if (!on) box.append(make("p", { kind: "hint", text: t("extensionsHint") }));
  if (list.length) box.append(make("ul", {}, ...list));
  else if (on) box.append(make("p", { kind: "quiet", text: t("noExtensions") }));
  if (on) box.append(make("p", { kind: "quiet", text: t("refreshTools") }));
  if (!fullAccess) box.append(make("div", { kind: "row" }, button(t(on ? "turnOff" : "turnOn"), change({ on: !on }), on ? "small" : "")));
}

const MARKS = { todo: "○", doing: "◐", done: "✓", dropped: "–" };

function showPlans(plans) {
  $("planSection").hidden = !plans.length;
  $("plans").replaceChildren(...plans.map((plan) => {
    const closed = plan.items.filter((i) => i.state === "done" || i.state === "dropped").length;
    const items = plan.items.map((i) =>
      make("li", { kind: i.state }, make("span", { text: MARKS[i.state] }), make("span", { kind: "grow", text: i.text }, ...(i.evidence ? [make("small", { text: (i.checked ? "✓ " : "") + i.evidence })] : []))));
    return make("div", {}, make("p", { text: `${plan.folder}: ${plan.goal} (${closed} ${t("of")} ${plan.items.length})` }), make("progress", { max: plan.items.length || 1, value: closed }), make("ul", {}, ...items));
  }));
}

// ---- ChatGPT ----

const PAGES = {
  tunnels: "https://platform.openai.com/settings/organization/tunnels",
  keys: "https://platform.openai.com/settings/organization/api-keys",
  plugins: "https://chatgpt.com/plugins",
};
const outside = (words, href) => make("a", { text: t(words), href, target: "_blank", rel: "noreferrer" });
const steps = (...items) => make("ol", { kind: "steps" }, ...items.map((item) => make("li", {}, ...[item].flat())));
let shownTunnel;

function field(id, words, type) {
  return [make("label", { text: t(words), htmlFor: id }), make("input", { id, type, autocomplete: "off", spellcheck: false })];
}

function tunnelForm(known) {
  const problem = make("p", { kind: "problem", hidden: true });
  const go = button(t("connect"), async () => {
    problem.hidden = true;
    go.disabled = true;
    try {
      await api("/api/tunnel", { id: $("tunnelId").value, key: $("tunnelKey").value });
      $("tunnelKey").value = "";
    } catch (error) {
      problem.textContent = error.message;
      problem.hidden = false;
      go.disabled = false;
    }
  }, "primary");
  const id = field("tunnelId", "tunnelId", "text");
  id[1].value = known || "";
  return [
    steps([make("p", { text: t("tunnelStep") }), make("p", {}, outside("openTunnels", PAGES.tunnels)), ...id],
      [make("p", { text: t("keyStep") }), make("p", {}, outside("openKeys", PAGES.keys)), ...field("tunnelKey", "tunnelKey", "password")]),
    problem, make("div", { kind: "row" }, go), make("p", { kind: "quiet", text: t("connectNote") }),
  ];
}

function showTunnel(tunnel) {
  // Drawn again only when something changed, so that typing is never interrupted.
  const now = JSON.stringify(tunnel);
  if (now === shownTunnel) return;
  shownTunnel = now;
  const off = button(t("disconnect"), () => api("/api/tunnel", {}).catch((e) => notice(e.message)));
  const again = () => make("details", {}, make("summary", { text: t("change") }), ...tunnelForm(tunnel.id));
  const parts = [make("h2", { text: t("connectChatgpt") })];
  if (tunnel.state === "off") {
    parts.push(make("p", { kind: "hint", text: t("chatgptHint") }), ...tunnelForm(tunnel.id));
  } else if (tunnel.state === "connected") {
    const copyId = button(t("copyId"), () => copy(tunnel.id, copyId));
    parts.push(make("p", { kind: "ok", text: `✓ ${t("tunnelConnected")}` }),
      make("details", { open: !localStorage.getItem("pluginAdded") }, make("summary", { text: t("addPlugin") }),
        steps([make("p", {}, outside("openPlugins", PAGES.plugins)), t("plugin1")], [t("plugin2"), make("div", { kind: "row" }, copyId)], t("plugin3"), t("plugin4"), t("plugin5"))),
      again(), make("div", { kind: "row" }, off));
    parts[2].addEventListener("toggle", () => (parts[2].open ? localStorage.removeItem("pluginAdded") : localStorage.setItem("pluginAdded", "1")));
  } else if (tunnel.state === "refused") {
    parts.push(make("p", { kind: "problem", text: t(`refused${tunnel.detail}`) }), ...tunnelForm(tunnel.id), make("div", { kind: "row" }, off));
  } else if (tunnel.state === "failed") {
    parts.push(make("pre", { kind: "problem", text: tunnel.detail }), make("p", { kind: "quiet", text: t("tunnelRetry") }), again(), make("div", { kind: "row" }, off));
  } else {
    parts.push(make("p", { text: t(tunnel.state === "downloading" ? "tunnelDownloading" : "tunnelStarting") }), make("div", { kind: "row" }, off));
  }
  $("chatgpt").replaceChildren(...parts);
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

let toldRound = 0;

function showClipboard({ on, stage, round, kept }) {
  $("byHand").hidden = on;
  const change = (now) => () => api("/api/clipboard", { on: now }).catch((e) => notice(e.message));
  const parts = [];
  if (on) {
    parts.push(make("p", { kind: stage === "ready" ? "ok" : ["kept", "nocode", "unavailable"].includes(stage) ? "warning" : "quiet", text: t(`clip_${stage}`) }));
    if (kept) {
      const copyKept = button(t("copyResult").replace(/^3\. /, ""), () => copy(kept, copyKept), "primary");
      parts.push(make("div", { kind: "row" }, copyKept));
    }
  } else {
    parts.push(make("p", { kind: "hint", text: t("clipHint") }));
  }
  parts.push(make("div", { kind: "row" }, button(t(on ? "clipOff" : "clipOn"), change(!on))));
  $("clipboard").replaceChildren(...parts);
  if (on && round > toldRound && (stage === "ready" || stage === "kept")) {
    toldRound = round;
    tell({ id: "clipboard", summary: t(`clip_${stage}`) }, "WebGBT");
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
  showExtensions(state.extensions, state.full_access);
  showTunnel(state.tunnel);
  showPlans(state.plans);
  showClipboard(state.clipboard);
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
offerNotifications();
$("notify").addEventListener("click", () => Notification.requestPermission().then(offerNotifications));
$("primer").addEventListener("click", async (event) => copy((await api("/api/primer")).text, event.target));
$("check").addEventListener("click", () => submitRelay(false));
$("rerun").addEventListener("click", () => submitRelay(true));
window.addEventListener("hashchange", () => signIn().then(() => location.reload()));
signIn().then(follow);
