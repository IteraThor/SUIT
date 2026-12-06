// SUIT Kiosk Controls - Background Service Worker
// SUIT installs this file as background-<version>.js (see kiosk.rs copy_extension): under its old name Chromium
// kept running a cached older copy.
// Talks to SUIT's native host com.suit.kiosk (`suit kiosk-host`):
// 1. In-page controls: power, light, exit kiosk, and the board config tab (content.js asks, this answers).
// 2. Kiosk screens: in a kiosk screen browser it keeps a port to the host open and opens the page SUIT asks
//    for. The open port also keeps this service worker alive; an alarm reconnects it should the port drop.
//    Any other browser (the single kiosk, an everyday Chromium) is told so by the host and closes the port.
const HOST = "com.suit.kiosk";

// ---- kiosk screen ----

let port = null;
let notScreen = false;
// Resolves with the host's hello: {screen, controls} in a kiosk screen browser, null anywhere else
let resolveHello;
let hello = new Promise((r) => (resolveHello = r));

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
  if (port || notScreen) return;
  try {
    port = chrome.runtime.connectNative(HOST);
  } catch (e) {
    port = null;
    resolveHello(null);
    return;
  }
  port.onMessage.addListener((msg) => {
    if (!msg) return;
    if (msg.action === "screen_hello" && msg.status === "ok") {
      resolveHello({ screen: msg.screen, controls: msg.controls !== false });
      chrome.alarms.create("suit-reconnect", { periodInMinutes: 0.5 });
    } else if (msg.status === "error" && !msg.action) {
      // not a kiosk screen browser: no page switches here, so no port and no reconnects
      notScreen = true;
      resolveHello(null);
      chrome.alarms.clear("suit-reconnect");
      port.disconnect();
      port = null;
    } else if (msg.action === "navigate" && typeof msg.url === "string" && msg.url) {
      navigate(msg.url).catch((e) => console.error("SUIT Kiosk: navigate failed", e));
    }
  });
  port.onDisconnect.addListener(() => {
    port = null;
    resolveHello(null);
    if (!notScreen) setTimeout(connect, 2000);
  });
  port.postMessage({ action: "screen_hello" });
}

chrome.alarms.onAlarm.addListener(() => connect());
chrome.runtime.onStartup.addListener(() => connect());
chrome.runtime.onInstalled.addListener(() => connect());
connect();

// ---- in-page controls ----

chrome.runtime.onMessage.addListener((request, sender, sendResponse) => {
  if (!request || !request.action) {
    sendResponse({ status: "error", error: "No action specified" });
    return false;
  }

  // Kiosk screens other than the main one show their page without controls
  if (request.action === "controls_wanted") {
    hello.then((h) => sendResponse({ status: "ok", show: !h || h.controls }));
    return true;
  }

  // 1. Handle Tab Operations
  if (request.action === "close_tab") {
    if (sender && sender.tab && sender.tab.id) {
      chrome.tabs.remove(sender.tab.id, () => {
        sendResponse({ status: "ok" });
      });
    } else {
      chrome.tabs.query({ active: true, currentWindow: true }, (tabs) => {
        if (tabs && tabs[0] && tabs[0].id) {
          chrome.tabs.remove(tabs[0].id, () => sendResponse({ status: "ok" }));
        } else {
          sendResponse({ status: "error", error: "No active tab found" });
        }
      });
    }
    return true;
  }

  if (request.action === "open_tab") {
    const targetUrl = request.url || "http://localhost:3180/config";
    chrome.tabs.create({ url: targetUrl }, (tab) => {
      sendResponse({ status: "ok", tabId: tab ? tab.id : null });
    });
    return true;
  }

  // 2. Handle System Operations via Native Messaging
  try {
    chrome.runtime.sendNativeMessage(
      HOST,
      request,
      (response) => {
        if (chrome.runtime.lastError) {
          console.error("SUIT Kiosk Native Message error:", chrome.runtime.lastError.message);
          sendResponse({
            status: "error",
            error: chrome.runtime.lastError.message
          });
        } else {
          sendResponse(response || { status: "ok" });
        }
      }
    );
  } catch (err) {
    console.error("Failed sending native message:", err);
    sendResponse({ status: "error", error: String(err) });
  }

  return true; // Required to keep sendResponse valid asynchronously
});
