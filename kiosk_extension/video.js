// The main video of a page: finds it, makes it fill the window and controls it. Injected into every frame of a tab, by the
// popup (only to find the video to send) and by the background of a kiosk screen browser (to show nothing but the
// video). It does nothing until one of its functions is called.
globalThis.suitVideo ??= (() => {
  const MIN_W = 200;
  const MIN_H = 110;
  let found = null; // the video scan() picked
  let shown = null; // the video, or the frame holding it, that fills this window
  let marked = [];
  let hidden = [];
  let listening = false;
  let chosen = null; // the video last controlled from the popup
  let held = false; // paused from there: leave it so
  let volume = null; // set there; a site may set its own again with its next video
  let grown = 0; // how often the length of `measured` grew: a live stream's does
  let measured = null;

  const sheet = new CSSStyleSheet();
  sheet.replaceSync(`
    [data-suit-video="root"] { overflow: hidden !important; background: #000 !important; }
    [data-suit-video]:not([data-suit-video="root"]) {
      display: block !important; position: fixed !important; inset: 0 !important; box-sizing: border-box !important;
      width: 100vw !important; height: 100vh !important; min-width: 0 !important; min-height: 0 !important;
      max-width: none !important; max-height: none !important; margin: 0 !important; padding: 0 !important;
      border: 0 !important; border-radius: 0 !important; overflow: visible !important; background: #000 !important;
    }
    /* what would tie a fixed box to an ancestor instead of the window, or hide it */
    [data-suit-video] {
      transform: none !important; translate: none !important; rotate: none !important; scale: none !important;
      filter: none !important; backdrop-filter: none !important; perspective: none !important;
      contain: none !important; container-type: normal !important; content-visibility: visible !important;
      will-change: auto !important; clip: auto !important; clip-path: none !important; mask: none !important;
      opacity: 1 !important; visibility: visible !important; transition: none !important; animation: none !important;
    }
    [data-suit-video="up"], [data-suit-video="player"] { z-index: 2147483647 !important; }
    /* unseen but still there: the ad blocker only answers a cookie notice that has not been taken off the page */
    [data-suit-video="up"] > :not([data-suit-video]), [data-suit-video-off] {
      opacity: 0 !important; pointer-events: none !important; transition: none !important; animation: none !important;
    }
    [data-suit-video="up"]::before, [data-suit-video="up"]::after { display: none !important; }
    video[data-suit-video] { object-fit: contain !important; }
  `);

  // Every match in the page, in web components (many players are one) only when the page itself has none
  function all(selector, root = document) {
    const hits = [...root.querySelectorAll(selector)];
    if (hits.some((e) => e.getBoundingClientRect().width >= MIN_W)) return hits;
    for (const e of root.querySelectorAll("*")) {
      if (!e.localName.includes("-")) continue;
      const shadow = chrome.dom.openOrClosedShadowRoot(e);
      if (shadow) hits.push(...all(selector, shadow));
    }
    return hits;
  }

  // This window's best video, null without one. `duration`: of the video that was sent, which wins over a bigger
  // one. Without it (in the tab to send from) the one playing wins, first of all one that is heard.
  function scan(duration) {
    if (shown && !(shown.isConnected && shown.getClientRects().length)) clear();
    if (shown) {
      tidy();
      if (shown.localName !== "video") return null;
      if (volume !== null && shown.volume !== volume) shown.volume = volume;
      return { filled: true };
    }
    const best = pick(duration);
    found = best && best.video;
    return best && { score: best.score, ...timing(found) };
  }

  const timing = (v) => ({ playing: !v.paused && !v.ended, time: v.ended ? 0 : v.currentTime, duration: Number.isFinite(v.duration) ? v.duration : 0 });

  function pick(duration) {
    let best = null;
    for (const v of all("video")) {
      const r = v.getBoundingClientRect();
      if (r.width < MIN_W || r.height < MIN_H || !v.checkVisibility({ visibilityProperty: true })) continue;
      const playing = !v.paused && !v.ended;
      const wins = duration ? sameLength(v, duration) : duration === undefined && playing && !v.muted;
      const score = r.width * r.height * (wins ? 100 : duration === undefined && playing ? 3 : 1);
      if (!best || best.score < score) best = { video: v, score };
    }
    return best;
  }

  // Watch whether the length of `v` keeps growing
  function measure(v) {
    if (measured === v) return;
    measured = v;
    grown = 0;
    let length = v.duration;
    v.addEventListener("emptied", () => (grown = 0));
    v.addEventListener("durationchange", () => {
      if (measured === v && v.duration > length + 0.5) grown++;
      length = v.duration;
    });
  }

  // For the player in the popup: does `command` with the video that fills this window, else with the page's main one,
  // and tells its state; null without one
  function player(command, value) {
    const mine = shown || (chosen && chosen.isConnected && chosen.getClientRects().length ? chosen : null);
    const best = mine ? { video: mine, score: 1e12 } : pick();
    if (!best || best.video.localName !== "video") return null;
    const v = best.video;
    if (command) chosen = v;
    if (command === "play" || command === "pause") {
      held = command === "pause";
      if (held) v.pause();
      else v.play().catch(() => {});
    }
    if (command === "seek") v.currentTime = value;
    if (command === "volume" || (command === "sound" && value)) {
      volume = command === "volume" ? value : v.volume || 0.5;
      v.volume = volume;
      v.muted = false;
    }
    measure(v);
    const about = navigator.mediaSession.metadata;
    const live = v.duration === Infinity || grown > 1;
    return { score: best.score, ...timing(v), live, volume: v.muted ? 0 : v.volume, title: about ? about.title : "", artist: about ? about.artist : "" };
  }

  // The place in the page a hidden video or a play button belongs to; null for none of a player's size
  function placeOf(e) {
    const size = (p) => p.getBoundingClientRect();
    for (e = parentOf(e); e && (size(e).width < MIN_W || size(e).height < MIN_H); ) e = parentOf(e);
    return e && e !== document.body && e !== document.documentElement && size(e).height <= innerHeight ? e : null;
  }

  // No video to be seen in this window: some sites show only a preview picture until it is tapped. The video lies
  // hidden next to it (tap its place in the page), or comes only then (tap the play button of the biggest player).
  function wake() {
    const place = all("video").map(placeOf).find((p) => p);
    if (place) {
      place.scrollIntoView({ block: "center", behavior: "instant" });
      const r = place.getBoundingClientRect();
      return tap(r.x + r.width / 2, r.y + r.height / 2, place);
    }
    let best = null;
    let most = 0;
    for (const b of all("button, [role=button]")) {
      const name = [b.ariaLabel, b.title, b.textContent, b.getAttribute("class")].join(" ");
      if (!/\b(play|abspielen|wiedergabe)\b/i.test(name) || b.closest("a[href]") || !b.checkVisibility({ visibilityProperty: true })) continue;
      const r = placeOf(b)?.getBoundingClientRect();
      if (!r || r.width * r.height <= most) continue;
      best = b;
      most = r.width * r.height;
    }
    if (best) best.click();
  }

  const sameLength = (v, duration) => Math.abs(v.duration - duration) < 2;

  function parentOf(e) {
    return e.assignedSlot || e.parentElement || e.getRootNode().host || null;
  }

  // The player around a video: the outermost element about its size, so the site's captions come along. A video
  // of another shape than its player leaves bars on two sides.
  function playerOf(video) {
    const v = video.getBoundingClientRect();
    let player = video;
    for (let e = parentOf(video); e && e !== document.body && e !== document.documentElement; e = parentOf(e)) {
      const r = e.getBoundingClientRect();
      const w = r.width / v.width;
      const h = r.height / v.height;
      if (Math.min(w, h) > 1.05 || Math.max(w, h) > 1.4) break;
      player = e;
    }
    return player;
  }

  function cover(el, player) {
    clear();
    shown = el;
    const part = player || playerOf(el);
    let role = "in";
    const roots = new Set();
    for (let e = el; e; e = parentOf(e)) {
      if (e === part) role = "player";
      const as = e === document.documentElement ? "root" : role;
      marked.push([e, as]);
      roots.add(e.getRootNode());
      if (role === "player") role = "up";
    }
    for (const r of roots) {
      if (!r.adoptedStyleSheets.includes(sheet)) r.adoptedStyleSheets = [...r.adoptedStyleSheets, sheet];
    }
    for (const [e, as] of marked) e.setAttribute("data-suit-video", as);
    tidy();
    // the player measures itself again: captions, controls and the picture quality follow its size
    window.dispatchEvent(new Event("resize"));
    if (window.parent !== window) window.parent.postMessage({ suitVideo: "cover" }, "*");
  }

  // Inside the player, what lies over the video (captions) stays; what is laid out next to it (a title, comments,
  // which may come later) goes
  function tidy() {
    // YouTube moves its player once the page around it is built: mark the way to what was moved again
    const moved = marked.findIndex(([e], i) => i + 1 < marked.length && parentOf(e) !== marked[i + 1][0]);
    if (moved >= 0) return cover(shown, marked.slice(0, moved + 1).findLast(([, as]) => as === "in" || as === "player")[0]);
    for (const [e, as] of marked) {
      if (as !== "in") continue;
      for (const c of e.parentNode.children) {
        if (c.hasAttribute("data-suit-video") || c.hasAttribute("data-suit-video-off") || !c.offsetWidth || !c.offsetHeight) continue;
        if (/absolute|fixed/.test(getComputedStyle(c).position)) continue;
        c.setAttribute("data-suit-video-off", "");
        hidden.push(c);
      }
    }
  }

  function clear() {
    for (const [e] of marked) e.removeAttribute("data-suit-video");
    for (const e of hidden) e.removeAttribute("data-suit-video-off");
    marked = [];
    hidden = [];
    shown = null;
  }

  // Frames inside this one may ask to fill it (kiosk screens only, never in the tab to send from)
  function listen() {
    if (listening) return;
    listening = true;
    window.addEventListener("message", (e) => {
      if (!e.data || e.data.suitVideo !== "cover") return;
      const frame = all("iframe").find((f) => f.contentWindow === e.source);
      if (frame) cover(frame);
    });
  }

  // Show the video scan() found and nothing else; play it, from second `start` once it is the one of length
  // `duration` (an ad may come first)
  function fill(start, duration) {
    const v = found;
    if (!v || !v.isConnected) return;
    cover(v);
    measure(v);
    held = false;
    let played = false;
    let idle = 0;
    let jumped = 0;
    const settled = Date.now() + 15000; // until then a site may stop it again, such as for its cookie notice
    const timer = setInterval(() => {
      if (shown !== v) return clearInterval(timer);
      tidy();
      if (start && duration && sameLength(v, duration)) {
        // YouTube's own page starts there by its address (kiosk_screens.rs browser_url)
        if (!(location.hostname.endsWith("youtube.com") && location.pathname === "/watch")) {
          v.currentTime = start;
          jumped = Date.now();
        }
        start = 0;
      }
      // a player that does not load what lies there: rather from the beginning than a still picture
      if (!v.seeking) jumped = 0;
      if (jumped && Date.now() - jumped > 8000) {
        v.currentTime = 0;
        jumped = 0;
      }
      if (!v.paused && v.currentTime > 0) played = true;
      const early = Date.now() < settled;
      // nothing to play yet: an embedded player loads its video only once its play button is tapped, there in the
      // middle. (Told to play now, the site's player might miss it and keep its preview picture on top.)
      const empty = !v.readyState && v.networkState !== HTMLMediaElement.NETWORK_LOADING;
      idle = empty ? idle + 1 : 0;
      if (early && idle && idle % 6 === 0) tap(innerWidth / 2, innerHeight / 2);
      if (!held && !empty && v.paused && !v.ended && (early || !played)) v.play().catch(() => {});
      // sites start it silent when nobody has tapped; whether this screen is heard is up to SUIT
      if (early && v.muted) v.muted = false;
      if (played && !early && !jumped && !(start && duration)) clearInterval(timer);
    }, 500);
  }

  // Tap what is seen at a point, only if it lies in `inside` (never a link: it would leave the page)
  function tap(x, y, inside) {
    let e = null;
    for (let root = document; root; root = e instanceof HTMLElement && chrome.dom.openOrClosedShadowRoot(e)) {
      const in_ = root.elementFromPoint(x, y);
      if (!in_ || in_ === e || (root === document && inside && !inside.contains(in_))) break;
      e = in_;
    }
    if (e && !e.closest("a[href]")) e.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, composed: true }));
  }

  function pause() {
    if (found) found.pause();
  }

  return { scan, wake, listen, fill, clear, pause, player };
})();
