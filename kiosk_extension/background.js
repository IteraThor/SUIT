// SUIT Kiosk Controls - Background Service Worker
// SUIT installs this file as background-<version>.js (see kiosk.rs copy_extension): under its old name Chromium
// kept running a cached older copy.
// Talks to SUIT's native host com.suit.kiosk (`suit kiosk-host`):
// 1. In-page controls: power, light, exit kiosk, and the board config tab (content.js asks, this answers).
// 2. Kiosk screens: in a kiosk screen browser it keeps a port to the host open and opens the page SUIT asks
//    for, with or without sound. The open port also keeps this service worker alive; an alarm reconnects it should the port drop.
//    Any other browser (the single kiosk, an everyday Chromium) is told so by the host and closes the port.
// 3. Only the video: a page address ending in #suit-video (popup.js adds it) shows its video and nothing else.
// 4. The player in the popup: the popup asks SUIT's host, that asks the kiosk screen's, that asks here.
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

// Every tab of this browser, also one the page opens later
let heard = true;
async function setSound(on) {
  heard = on;
  for (const t of await chrome.tabs.query({})) await chrome.tabs.update(t.id, { muted: !on });
}
chrome.tabs.onCreated.addListener((t) => {
  if (!heard) chrome.tabs.update(t.id, { muted: true });
});

async function navigate(page) {
  const wasVideo = !!video;
  const url = setPage(page);
  const tab = await kioskTab();
  if (tab && tab.id !== undefined) {
    await chrome.tabs.update(tab.id, { url });
    // the page it shows already, with the video filling it or to be filled: start over (an address with a #
    // would only jump within the page)
    const bare = (u) => (u || "").split("#")[0];
    if ((wasVideo || video) && bare(tab.url) === bare(url)) await chrome.tabs.reload(tab.id);
  } else {
    await chrome.tabs.create({ url });
  }
}

// ---- only the video of the page ----

const VIDEO_MARK = /#suit-video(?:=(\d+),(\d+))?$/;
let video = null; // {start, duration} while the page shows only its video

// Takes the page SUIT wants shown; returns its address without the mark
function setPage(page) {
  const m = VIDEO_MARK.exec(page);
  skipped = 0;
  video = m && { start: Number(m[1] || 0), duration: Number(m[2] || 0), seen: null, filled: false, missed: 0 };
  if (video) showVideo(video);
  return page.replace(VIDEO_MARK, "");
}

// Runs in every frame of the tab, or in one
const run = (tabId, func, args = [], frameId, world = "ISOLATED") =>
  chrome.scripting.executeScript({ target: frameId === undefined ? { tabId, allFrames: true } : { tabId, frameIds: [frameId] }, func, args, world, injectImmediately: true });
const loadVideo = (tabId) => chrome.scripting.executeScript({ target: { tabId, allFrames: true }, files: ["video.js"], injectImmediately: true });

// Looks for the video until it fills the screen, then keeps an eye on it: a player may replace it, a page may
// load again. Goes on for as long as `v` is what the screen shows.
async function showVideo(v) {
  if (video !== v) return;
  try {
    const { id: tabId } = await kioskTab();
    await loadVideo(tabId);
    const hits = (await run(tabId, (d) => suitVideo.scan(d), [v.duration])).filter((f) => f.result);
    if (hits.some((f) => f.result.filled)) {
      v.filled = true;
    } else if (v.filled) {
      // it is gone: show the page again, a video in it is hidden until then
      v.filled = false;
      await run(tabId, () => suitVideo.clear());
    } else {
      const best = hits.sort((a, b) => b.result.score - a.result.score)[0];
      // the same one twice in a row: the page has settled
      if (best && best.documentId === v.seen && video === v) {
        await run(tabId, () => suitVideo.listen());
        await run(tabId, (s, d) => suitVideo.fill(s, d), [v.start, v.duration], best.frameId);
      }
      v.seen = best ? best.documentId : null;
      // none for some seconds: it may have to be woken, tried a few times
      if (!best && ++v.missed % 6 === 0 && v.missed <= 30) await run(tabId, () => suitVideo.wake());
    }
  } catch (e) {
    // the page is just loading, or takes no scripts
  }
  setTimeout(() => showVideo(v), v.filled ? 3000 : 700);
}

// ---- the player in the popup ----

let skipped = 0; // videos gone on from with Next, to go back to

// Does `command` with what plays here, then tells its state; null when the page has no video
async function media({ command, value, picture }) {
  const tab = await kioskTab();
  await loadVideo(tab.id);
  const [best] = (await run(tab.id, () => suitVideo.player())).filter((f) => f.result).sort((a, b) => b.result.score - a.result.score);
  if (!best) return null;
  // the page's own next and previous (tracks.js); YouTube has its buttons instead, hidden for a single video although
  // the one to come next is known
  const track = (action) => run(tab.id, (a) => {
    const act = (name, button) => {
      const handler = window.__suitTracks?.[name];
      if (handler) return () => handler({ action: name });
      const b = document.querySelector(button);
      return b && b.ariaDisabled !== "true" && (b.href || getComputedStyle(b).display !== "none") ? () => b.click() : null;
    };
    const next = act("nexttrack", ".ytp-next-button");
    const previous = act("previoustrack", ".ytp-prev-button");
    if (a) (a === "nexttrack" ? next : previous)?.();
    return { next: !!next, previous: !!previous };
  }, [action], best.frameId, "MAIN").then(([f]) => f.result);
  const tracks = await track(null);
  if (command === "next") {
    await track("nexttrack");
    skipped++;
  } else if (command === "previous" && tracks.previous) {
    await track("previoustrack");
  } else if (command === "previous" && skipped && best.result.time < 5) {
    skipped--;
    await chrome.tabs.goBack(tab.id);
  } else if (command === "previous") {
    [command, value] = ["seek", 0];
  }
  const [now] = await run(tab.id, (c, v) => suitVideo.player(c, v), [command || null, value ?? null], best.frameId);
  return { ...now.result, ...tracks, title: now.result.title || tab.title, picture: picture ? await pictureOf(tab).catch(() => null) : undefined };
}

// What the screen shows, small
async function pictureOf(tab) {
  const shot = await fetch(await chrome.tabs.captureVisibleTab(tab.windowId, { format: "jpeg", quality: 80 }));
  const small = await createImageBitmap(await shot.blob(), { resizeWidth: 576, resizeQuality: "medium" });
  const canvas = new OffscreenCanvas(small.width, small.height);
  canvas.getContext("2d").drawImage(small, 0, 0);
  const reader = new FileReader();
  reader.readAsDataURL(await canvas.convertToBlob({ type: "image/jpeg", quality: 0.7 }));
  return new Promise((r) => (reader.onload = () => r(reader.result)));
}

async function keepTracks() {
  if ((await chrome.scripting.getRegisteredContentScripts()).length) return;
  await chrome.scripting.registerContentScripts([{ id: "tracks", js: ["tracks.js"], matches: ["<all_urls>"], allFrames: true, runAt: "document_start", world: "MAIN" }]);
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
      // the browser was started with this page, without the mark
      if (msg.page) setPage(msg.page);
      keepTracks().catch((e) => console.error("SUIT Kiosk: no next and previous", e));
      chrome.alarms.create("suit-reconnect", { periodInMinutes: 0.5 });
    } else if (msg.status === "error" && !msg.action) {
      // not a kiosk screen browser: no page switches here, so no port and no reconnects
      notScreen = true;
      resolveHello(null);
      chrome.alarms.clear("suit-reconnect");
      port.disconnect();
      port = null;
    } else if (msg.action === "media") {
      const to = port;
      media(msg).catch(() => null).then((m) => to.postMessage({ action: "media_reply", ask: msg.ask, media: m }));
    } else if (msg.action === "sound") {
      setSound(msg.on).catch((e) => console.error("SUIT Kiosk: sound not set", e));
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
