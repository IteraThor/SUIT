// SUIT Kiosk Screen: keeps a native messaging port to SUIT (`suit kiosk-host`) open and opens the page
// SUIT asks for in this kiosk screen's tab. The open port also keeps this service worker alive; an alarm
// reconnects it should the port drop.
const HOST = "com.suit.kiosk";
let port = null;

async function kioskTab() {
  const [active] = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
  if (active) return active;
  const [any] = await chrome.tabs.query({});
  return any || null;
}

async function navigate(url) {
  const tab = await kioskTab();
  if (tab && tab.id !== undefined) {
    await chrome.tabs.update(tab.id, { url });
  } else {
    await chrome.tabs.create({ url });
  }
}

function connect() {
  if (port) return;
  try {
    port = chrome.runtime.connectNative(HOST);
  } catch (e) {
    port = null;
    return;
  }
  port.onMessage.addListener((msg) => {
    if (msg && msg.action === "navigate" && typeof msg.url === "string" && msg.url) {
      navigate(msg.url).catch((e) => console.error("SUIT Kiosk Screen: navigate failed", e));
    }
  });
  port.onDisconnect.addListener(() => {
    port = null;
    setTimeout(connect, 2000);
  });
  port.postMessage({ action: "screen_hello" });
}

chrome.alarms.create("suit-reconnect", { periodInMinutes: 0.5 });
chrome.alarms.onAlarm.addListener(() => connect());
chrome.runtime.onStartup.addListener(() => connect());
chrome.runtime.onInstalled.addListener(() => connect());
connect();
