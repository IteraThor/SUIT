// Send to Kiosk Screen: the page in this tab replaces what a kiosk screen shows, until the next scene switch
// (or Back to scene). SUIT's native host lists the screens and sends the page. With a video in the page there is a
// choice: the whole page, or only the video, which fills the screen and goes on where it is here. Either goes with or
// without sound. Below a screen that plays a video: a player for it, as a phone has one.
const HOST = "com.suit.kiosk";
const SCREEN_ICON =
  '<svg viewBox="0 0 24 24"><path d="M21 3H3a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h7v2H8v2h8v-2h-2v-2h7a2 2 0 0 0 2-2V5a2 2 0 0 0-2-2zm0 13H3V5h18v11z"/></svg>';

const list = document.getElementById("list");
const footer = document.getElementById("footer");
const modes = document.getElementById("mode");
const sounds = document.getElementById("sound");
let tab = null;
let video = null; // {frameId, playing, time, duration} of the page's main video
let mode = "page";
let sound = "off";
let pageSound = "off"; // how a page is sent until the user picks: as the screens are set in SUIT

// One connection while the popup is open: starting SUIT's host takes a second or more. It answers in order.
let port = null;
const waiting = [];

function ask(msg) {
  return new Promise((resolve) => {
    if (!port) {
      port = chrome.runtime.connectNative(HOST);
      port.onMessage.addListener((r) => waiting.shift()?.(r));
      port.onDisconnect.addListener(() => {
        const error = chrome.runtime.lastError ? chrome.runtime.lastError.message : "No answer from SUIT";
        port = null;
        for (const answer of waiting.splice(0)) answer({ status: "error", error });
      });
    }
    waiting.push(resolve);
    port.postMessage(msg);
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

// ---- player ----

const ICONS = {
  previous: "M6 6h2v12H6zm3.5 6 8.5 6V6z",
  play: "M8 5v14l11-7z",
  pause: "M6 5h4v14H6zm8 0h4v14h-4z",
  next: "M6 18l8.5-6L6 6v12zM16 6v12h2V6z",
  on: "M3 9v6h4l5 5V4L7 9H3zm13.5 3A4.5 4.5 0 0 0 14 8v8a4.5 4.5 0 0 0 2.5-4zM14 3.2v2.1a7 7 0 0 1 0 13.4v2.1a9 9 0 0 0 0-17.6z",
  off: "M3 9v6h4l5 5V4L7 9H3zm18.5.9-1.4-1.4L18 10.6l-2.1-2.1-1.4 1.4 2.1 2.1-2.1 2.1 1.4 1.4 2.1-2.1 2.1 2.1 1.4-1.4-2.1-2.1z",
};
const players = new Map(); // screen id -> its player, kept while the list is drawn again

function clock(s) {
  const [h, m, sec] = [Math.floor(s / 3600), Math.floor(s / 60) % 60, String(Math.floor(s) % 60).padStart(2, "0")];
  return h ? h + ":" + String(m).padStart(2, "0") + ":" + sec : m + ":" + sec;
}

function player(id) {
  if (players.has(id)) return players.get(id);
  const box = el("div", "player");
  box.hidden = true;
  let now = null; // what plays there, as last heard
  let asked = 0;
  let pictured = 0;

  async function tell(command, value) {
    const n = ++asked;
    const picture = !!command || Date.now() - pictured > 2500;
    const r = await ask({ action: "media", screen: id, command, value, picture });
    // a newer question is on its way: its answer counts
    if (n === asked) show(r.status === "ok" && r.media ? { ...r.media, heard: r.sound && r.media.volume > 0 } : null);
  }

  const key = (name, label, press) => {
    const b = el("button", name);
    b.innerHTML = '<svg viewBox="0 0 24 24"><path/></svg>';
    b.addEventListener("click", press);
    b.show = (icon, text) => {
      b.firstChild.firstChild.setAttribute("d", ICONS[icon]);
      b.title = b.ariaLabel = text;
    };
    b.show(name === "sound" ? "on" : name, label);
    return b;
  };
  // While it is dragged it shows the finger's place, not what is heard from the screen
  const slider = (label, max, step) => {
    const s = el("input");
    Object.assign(s, { type: "range", min: 0, max, step, value: 0, ariaLabel: label });
    s.addEventListener("input", () => { s.held = true; fill(s); });
    s.addEventListener("change", () => (s.held = false));
    return s;
  };
  const fill = (s, value) => {
    if (value !== undefined && !s.held) s.value = value;
    s.style.setProperty("--done", (s.max > 0 ? (s.value / s.max) * 100 : 0) + "%");
  };

  const picture = el("img");
  picture.alt = "";
  const previous = key("previous", "Previous", () => tell("previous"));
  const play = key("play", "Play", () => {
    const command = now.playing ? "pause" : "play";
    show({ ...now, playing: !now.playing });
    tell(command);
  });
  const next = key("next", "Next", () => tell("next"));
  const keys = el("div", "keys");
  keys.append(previous, play, next);
  const screen = el("div", "picture");
  screen.append(picture, keys);

  const title = el("div", "title");
  const artist = el("div", "artist");
  const at = el("span");
  const end = el("span");
  const seek = slider("Position", 1, 1);
  seek.addEventListener("input", () => (at.textContent = clock(seek.value)));
  seek.addEventListener("change", () => tell("seek", +seek.value));
  const time = el("div", "bar time");
  time.append(at, seek, end);

  const sound = key("sound", "Sound", () => {
    show({ ...now, heard: !now.heard });
    tell("sound", now.heard);
  });
  const volume = slider("Volume", 1, 0.01);
  let sending = false;
  volume.addEventListener("input", async () => {
    if (sending) return;
    sending = true;
    for (let sent = null; sent !== volume.value; ) await tell("volume", +(sent = volume.value));
    sending = false;
  });
  const loud = el("div", "bar");
  loud.append(sound, volume);
  box.append(screen, title, artist, time, loud);

  function show(m) {
    now = m;
    box.hidden = !m;
    if (!m) return;
    if (m.picture) {
      picture.src = m.picture;
      pictured = Date.now();
    }
    title.textContent = m.title;
    artist.textContent = m.artist;
    play.show(m.playing ? "pause" : "play", m.playing ? "Pause" : "Play");
    previous.disabled = !m.previous && (m.live || !m.duration);
    next.disabled = !m.next;
    time.classList.toggle("live", m.live || !m.duration);
    if (!seek.held) at.textContent = m.live ? "Live" : clock(m.time);
    end.textContent = m.duration ? clock(m.duration) : "";
    seek.max = Math.max(1, Math.floor(m.duration));
    fill(seek, m.time);
    sound.show(m.heard ? "on" : "off", m.heard ? "Mute" : "Unmute");
    loud.classList.toggle("off", !m.heard);
    fill(volume, m.volume);
  }

  const p = { box, tell };
  players.set(id, p);
  return p;
}

let watched = []; // the screens to ask what they play
async function watch() {
  for (const id of watched) await player(id).tell();
  setTimeout(watch, 1000);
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
  pageSound = r.screens.some((s) => s.sound) ? "on" : "off";
  setMode(mode);
  sounds.hidden = !ok;
  watched = r.screens.filter((s) => s.running).map((s) => s.id);
  list.replaceChildren(
    ...r.screens.flatMap((s) => {
      const row = el("div", "row");
      const btn = el("button", "screen");
      btn.disabled = !ok;
      btn.title = ok ? "Show it on " + s.name : "";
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
      return [row, player(s.id).box];
    })
  );
  footer.textContent = ok ? "Shown until the next scene switch." : "Only web pages (http, https) can be sent.";
}

function setMode(m) {
  mode = m;
  for (const b of modes.children) b.setAttribute("aria-pressed", String(b.dataset.mode === m));
  // what was picked last, for pages and videos apart
  showSound(localStorage.getItem("sound-" + m) || (m === "video" ? "on" : pageSound));
}

function showSound(s) {
  sound = s;
  for (const b of sounds.children) b.setAttribute("aria-pressed", String(b.dataset.sound === s));
}

function pickSound(s) {
  localStorage.setItem("sound-" + mode, s);
  showSound(s);
}

const inTab = (target, what) => chrome.scripting.executeScript({ target: { tabId: tab.id, ...target }, injectImmediately: true, ...what });

async function findVideo() {
  if (!sendable(tab && tab.url)) return;
  try {
    await inTab({ allFrames: true }, { files: ["video.js"] });
    const hits = (await inTab({ allFrames: true }, { func: () => suitVideo.scan() })).filter((f) => f.result);
    hits.sort((a, b) => b.result.score - a.result.score);
    if (hits.length) video = { frameId: hits[0].frameId, ...hits[0].result };
  } catch (e) {
    // a page that takes no scripts, such as the Chrome Web Store
  }
  if (!video) return;
  setMode(video.playing || video.time > 0 ? "video" : "page");
  modes.hidden = false;
}

// The page's address for a kiosk screen; the extension there reads the mark (background.js)
function address() {
  if (mode !== "video") return tab.url;
  return tab.url + "#suit-video" + (video.duration ? "=" + Math.floor(video.time) + "," + Math.round(video.duration) : "");
}

async function send(s, btn) {
  const loud = sound === "on";
  btn.disabled = true;
  if (mode === "video") {
    // where it is now, not when the popup opened
    const [now] = await inTab({ frameIds: [video.frameId] }, { func: () => suitVideo.scan() }).catch(() => []);
    if (now && now.result) Object.assign(video, now.result);
  }
  const r = await ask({ action: "send_to_screen", screen: s.id, url: address(), sound: loud });
  if (r.status !== "ok") {
    footer.textContent = "Not sent: " + (r.error || "unknown error");
    btn.disabled = false;
    return;
  }
  await render();
  footer.textContent = "Sent to " + s.name + ".";
  // heard on the screen: not here too
  if (loud && video) inTab({ frameIds: [video.frameId] }, { func: () => suitVideo.pause() }).catch(() => {});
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
  for (const b of modes.children) b.addEventListener("click", () => setMode(b.dataset.mode));
  for (const b of sounds.children) b.addEventListener("click", () => pickSound(b.dataset.sound));
  findVideo();
  render().then(watch);
});
