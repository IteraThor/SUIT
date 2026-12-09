// Send to Kiosk Screen: the page in this tab replaces what a kiosk screen shows, until the next scene switch
// (or Back to scene). SUIT's native host lists the screens and sends the page.
const HOST = "com.suit.kiosk";
const SCREEN_ICON =
  '<svg viewBox="0 0 24 24"><path d="M21 3H3a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h7v2H8v2h8v-2h-2v-2h7a2 2 0 0 0 2-2V5a2 2 0 0 0-2-2zm0 13H3V5h18v11z"/></svg>';

const list = document.getElementById("list");
const footer = document.getElementById("footer");
let tab = null;

function ask(msg) {
  return new Promise((resolve) => {
    try {
      chrome.runtime.sendNativeMessage(HOST, msg, (r) => {
        if (chrome.runtime.lastError) resolve({ status: "error", error: chrome.runtime.lastError.message });
        else resolve(r || { status: "error", error: "No answer from SUIT" });
      });
    } catch (e) {
      resolve({ status: "error", error: String(e) });
    }
  });
}

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

function note(text, error) {
  list.replaceChildren(el("div", error ? "note error" : "note", text));
}

const sendable = (url) => /^https?:\/\//.test(url || "");

async function render() {
  const r = await ask({ action: "list_screens" });
  if (r.status !== "ok") {
    note("SUIT did not answer: " + (r.error || "unknown error"), true);
    return;
  }
  if (!r.screens.length) {
    note("No kiosk screens yet. Make a screen a kiosk screen in SUIT → Kiosk.");
    return;
  }
  if (r.mirror) {
    note("The kiosk is off: the screens mirror the touchscreen now.");
    return;
  }
  const ok = sendable(tab && tab.url);
  list.replaceChildren(
    ...r.screens.map((s) => {
      const row = el("div", "row");
      const btn = el("button", "screen");
      btn.disabled = !ok;
      btn.title = ok ? "Show this page on " + s.name : "";
      btn.insertAdjacentHTML("afterbegin", SCREEN_ICON);
      const info = el("div", "info");
      info.append(el("div", "name", s.name + "  ·  " + s.connector), el("div", "now", "Shows " + s.label + (s.sent ? " (sent)" : "")));
      btn.append(info);
      if (!s.running) btn.append(el("span", "badge", "off"));
      btn.addEventListener("click", () => send(s, btn));
      row.append(btn);
      if (s.sent) {
        const back = el("button", "restore", "Back to scene");
        back.title = "Show " + s.scene_label + " again (scene " + r.scene + ")";
        back.addEventListener("click", () => restore(s, back));
        row.append(back);
      }
      return row;
    })
  );
  footer.textContent = ok ? "Shown until the next scene switch." : "Only web pages (http, https) can be sent.";
}

async function send(s, btn) {
  btn.disabled = true;
  const r = await ask({ action: "send_to_screen", screen: s.id, url: tab.url });
  if (r.status !== "ok") {
    footer.textContent = "Not sent: " + (r.error || "unknown error");
    btn.disabled = false;
    return;
  }
  await render();
  footer.textContent = "Sent to " + s.name + ".";
}

async function restore(s, btn) {
  btn.disabled = true;
  const r = await ask({ action: "restore_screen", screen: s.id });
  await render();
  footer.textContent = r.status === "ok" ? s.name + " shows its scene again." : "Failed: " + (r.error || "unknown error");
}

chrome.tabs.query({ active: true, currentWindow: true }, (tabs) => {
  tab = tabs && tabs[0];
  document.getElementById("page").textContent = (tab && (tab.title || tab.url)) || "";
  render();
});
