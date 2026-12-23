// Only the video of a page on a kiosk screen (kiosk_extension/video.js, background.js), in a headless Chromium with
// made-up pages: node tools/kiosk-screens-test/video.mjs   (needs chromium-browser, ffmpeg and node 22)
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "suit-video-test-"));
const ext = path.resolve(import.meta.dirname, "../../kiosk_extension");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
execFileSync("ffmpeg", ["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=640x360:rate=10:duration=60", "-c:v", "libvpx", "-b:v", "300k", path.join(tmp, "v.webm")]);
execFileSync("ffmpeg", ["-loglevel", "error", "-f", "lavfi", "-i", "color=c=red:size=320x180:rate=10:duration=5", "-c:v", "libvpx", path.join(tmp, "ad.webm")]);

// The traps of real pages: a header on top of everything, transformed and clipped parents, a title that comes later
// next to the player, a clip that plays by itself, a player in a frame of another site, one in a web component,
// players that show only a picture until it is tapped, one that is moved while it plays
const ad = '<video src="ad.webm" width=320 height=180 muted autoplay loop></video>';
const pages = {
  "plain.html": `<header style="position:sticky;top:0;z-index:2147483647;background:#fc0">Header</header>${ad}
    <main style="transform:translateZ(0);contain:paint;overflow:hidden;width:900px"><div id="column" style="width:640px"><div style="position:relative;width:640px;height:360px;filter:brightness(1)">
    <video id="v" src="v.webm" style="width:640px;height:360px"></video><div id="caption" style="position:absolute;bottom:9px">Caption</div></div></div></main>
    <script>setTimeout(() => { const t = document.createElement("h1"); t.id = "title"; t.textContent = "Title"; document.getElementById("column").append(t); }, 3000)</script>`,
  "frame.html": `<h1>News</h1><div style="transform:scale(1);width:800px;overflow:hidden"><iframe src="http://127.0.0.1:PORT/player.html" width=800 height=450></iframe></div>${ad}`,
  "player.html": '<body style="margin:0"><video id="v" src="v.webm" style="width:100%;height:100%"></video>',
  "component.html": `<my-player></my-player><script>customElements.define("my-player", class extends HTMLElement { connectedCallback() {
    window.shadow = this.attachShadow({ mode: "closed" }); shadow.innerHTML = '<div style="width:640px;transform:rotate(0)"><video id="v" src="v.webm" width=640 height=360></video></div>'; } })</script>`,
  "preview.html": `<h1>Live</h1><div style="width:640px;height:360px"><img id="picture" style="width:640px;height:360px;background:#08f"><div id="hidden" style="display:none"><video id="v" width=640 height=360></video></div></div>
    <script>picture.onclick = () => { picture.remove(); hidden.style.display = ""; v.src = "v.webm"; }</script>`,
  "moved.html": `<div id="early"><div id="box" style="width:640px;height:360px"><video id="v" src="v.webm" width=640 height=360></video></div></div><main><section id="late"></section></main>
    <script>navigator.mediaSession.setActionHandler("nexttrack", () => (document.title = "next one")); setTimeout(() => { late.append(box); early.remove(); }, 4000)</script>`,
  "button.html": `<button onclick="document.title = 'wrong'">Playlist</button><div id="player" style="width:640px;height:360px;background:#08f"><button aria-label="Video abspielen">▶</button></div>
    <script>player.firstChild.onclick = () => { player.innerHTML = '<video id="v" src="v.webm" width=640 height=360></video>'; }</script>`,
};
const server = http.createServer((q, r) => {
  const name = path.basename(new URL(q.url, "http://x").pathname);
  if (pages[name]) return r.writeHead(200, { "content-type": "text/html" }).end("<!doctype html>" + pages[name].replace("PORT", server.address().port));
  const f = path.join(tmp, name);
  if (!name.endsWith(".webm") || !fs.existsSync(f)) return r.writeHead(404).end();
  const all = fs.readFileSync(f);
  const [, from = 0, to] = /bytes=(\d+)-(\d*)/.exec(q.headers.range || "") || [];
  const part = all.subarray(+from, to ? +to + 1 : undefined);
  r.writeHead(206, { "content-type": "video/webm", "content-range": `bytes ${from}-${+from + part.length - 1}/${all.length}` }).end(part);
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const site = `http://localhost:${server.address().port}/`;

const chromium = spawn("chromium-browser", ["--headless=new", "--mute-audio", "--no-first-run", "--autoplay-policy=no-user-gesture-required", "--window-size=1280,800", "--remote-debugging-port=0", `--user-data-dir=${tmp}/profile`, `--load-extension=${ext}`, "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
const address = await new Promise((r) => { let t = ""; chromium.stderr.on("data", (d) => { t += d; const m = /ws:\S+/.exec(t); if (m) r(m[0]); }); });
const ws = new WebSocket(address);
await new Promise((r) => (ws.onopen = r));
const waiting = new Map();
let n = 0;
ws.onmessage = (m) => { const d = JSON.parse(m.data); if (waiting.has(d.id)) waiting.get(d.id)(d); };
const send = (method, params = {}, sessionId) => new Promise((r) => { waiting.set(++n, (d) => r(d.result || Promise.reject(new Error(d.error.message)))); ws.send(JSON.stringify({ id: n, method, params, sessionId })); });
async function run(match, expression) {
  for (let i = 0; ; i++) {
    const t = (await send("Target.getTargets", { filter: [{}] })).targetInfos.find(match);
    if (t) {
      const { sessionId } = await send("Target.attachToTarget", { targetId: t.targetId, flatten: true });
      const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }, sessionId);
      if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception.description);
      return r.result.value;
    }
    if (i > 50) throw new Error("no such target: " + match);
    await sleep(200);
  }
}
const worker = (t) => t.type === "service_worker" && t.url === "chrome-extension://ifmcoidaalmjijjhnpafmjngeceapboj/background.js";
const show = (page) => run(worker, `navigate(${JSON.stringify(site + page)})`);
const STATE = `(() => { const v = (window.shadow || document).querySelector("#v"), r = v.getBoundingClientRect(), seen = (id) => { const e = document.getElementById(id); return !!e && e.checkVisibility({ opacityProperty: true }); };
  return { fills: r.x === 0 && r.y === 0 && r.width === innerWidth && r.height === innerHeight, wide: innerWidth > 1000, time: v.currentTime, playing: !v.paused, seen: v.checkVisibility({ opacityProperty: true }), caption: seen("caption"), title: seen("title"), header: !!document.querySelector("header")?.checkVisibility({ opacityProperty: true }) }; })()`;
const top = (t) => t.type === "page";

let failed = 0;
function check(what, ok, got) {
  console.log((ok ? "ok    " : "FAILED ") + what + (ok ? "" : " " + JSON.stringify(got)));
  if (!ok) failed++;
}
try {
  await run(worker, "keepTracks()");
  await show("plain.html#/route#suit-video=20,60");
  await sleep(7000);
  let s = await run(top, STATE);
  check("the video fills the screen and plays from where it was", s.fills && s.wide && s.playing && s.time > 20 && s.time < 35, s);
  check("its caption shows, the page around it does not", s.caption && !s.title && !s.header, s);
  check("the page never sees the mark", (await run(top, "location.href")) === site + "plain.html#/route");
  await show("plain.html#/route");
  await sleep(5000);
  s = await run(top, STATE);
  check("the same address as a whole page again", !s.fills && s.header && s.title && !s.playing, s);
  await show("frame.html#suit-video=30,60");
  await sleep(6000);
  s = await run((t) => t.url.endsWith("/player.html"), STATE);
  check("a player in another site's frame", s.fills && s.wide && s.playing && s.time > 30, s);
  await show("component.html#suit-video");
  await sleep(5000);
  s = await run(top, STATE);
  check("a player in a web component", s.fills && s.playing && s.time > 0, s);
  for (const [page, what] of [["preview", "a video hidden behind its preview picture"], ["button", "a video that comes with its play button"], ["moved", "a player that is moved while it plays"]]) {
    await show(page + ".html#suit-video");
    await sleep(11000);
    s = await run(top, STATE);
    check(what, s.fills && s.seen && s.playing && s.time > 0, s);
  }
  // the popup's player, on that last page
  const media = (m) => run(worker, `media(${JSON.stringify(m)})`);
  s = await media({ command: "pause" });
  await sleep(2000);
  const still = await media({ command: "volume", value: 0.25 });
  check("paused from the popup it stays so, and its volume follows", !s.playing && !still.playing && still.time === s.time && still.volume === 0.25 && still.duration === 60 && !still.live, { s, still });
  await media({ command: "seek", value: 40 });
  s = await media({ command: "play" });
  await sleep(1500);
  const later = await media({ picture: true });
  check("jumps, plays on, sends a picture", s.playing && later.time > 40 && later.time < 45 && later.picture.startsWith("data:image/jpeg"), { s, later });
  await media({ command: "next" });
  s = await media({ command: "previous" });
  check("next is the page's own, previous without one starts over", s.next && !s.previous && s.time < 1 && (await run(top, "document.title")) === "next one", s);
  const muted = () => run(worker, "chrome.tabs.query({}).then((t) => t.map((x) => x.mutedInfo.muted).join())");
  await run(worker, "setSound(false)");
  await show("plain.html");
  await run(worker, "chrome.tabs.create({ url: 'about:blank' })");
  await sleep(2000);
  const off = await muted();
  await run(worker, "setSound(true)");
  const on = await muted();
  check("without sound also on the next page and in a new tab, then with sound", off === "true,true" && on === "false,false", { off, on });
} finally {
  chromium.kill();
  await new Promise((r) => chromium.on("exit", r));
  server.close();
  ws.close();
  await sleep(500);
  fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 5 });
}
process.exit(failed ? 1 : 0);
