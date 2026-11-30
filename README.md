<div align="center">
  <img src="assets/icons/suit-icon.png" alt="SUIT for Fedora Logo" width="120">
  <h1>SUIT for Fedora</h1>
  <p><strong>Setup Utilities by IteraThor for Autodarts on Fedora Linux</strong></p>
  <p>📋 <a href="docs/updates/README.md"><strong>Update Log</strong></a>: what's new, with screenshots and how-tos</p>
</div>

---

## Quick Install

To install SUIT, copy and run this single command in your terminal:

```bash
git clone https://github.com/IteraThor/SUIT.git && cd SUIT && chmod +x install.sh && ./install.sh
```

Launch **SUIT for Fedora** directly from your application menu or Dash favorites once installed.

Since version 0.7.0 SUIT is written in Rust. An existing Python install switches over with the in-app **Update** button: the first start after the update downloads the new version, which usually takes under a minute.

---

## Uninstalling SUIT for Fedora

To remove SUIT for Fedora, its background services, autostarts, and desktop launchers:

```bash
cd SUIT && ./uninstall.sh
```
*(Optional: pass `./uninstall.sh --purge` to also delete saved camera profiles and display configurations).*

---

## Features & Modes

### 1. Main Dashboard
Modern Libadwaita touch menu providing rapid access to all system tools and live status.

<div align="center">
  <img src="docs/assets/screenshots/01-main-dashboard.png" alt="SUIT Main Dashboard" width="700">
</div>

* Large 44px+ touch targets optimized for touchscreens.
* Quick access to community resources, Discord, and 3D print models.
* Integrated one-click update checker.

---

### 2. System Utilities & Touchscreen Tweaks
One-click performance, display, and desktop optimizations for dartboard machines. The **Essentials** tab holds everything *Apply All* sets up; the **Extras** tab has the optional tweaks (touchscreen tweaks, minimal desktop, Fast Boot, hardware overlay, advanced tools).

<div align="center">
  <img src="docs/assets/screenshots/02-system-tweaks.png" alt="System Utilities and Touchscreen Tweaks" width="700">
</div>

* **Touchscreen Tweaks**: Enlarges GNOME top bar to 54px, expands button touch padding, enables On-Screen Keyboard (OSK), and restores window Minimize/Maximize buttons across Chromium and desktop apps.
* **Minimal Desktop**: One switch for a cleaner rig desktop: a dock with your favorite and running apps sits on the wallpaper (windows simply cover it), and top bar icons and quick settings a dart machine never needs (accessibility, microphone, power mode, night light, dark style, do not disturb) are hidden. When AutoGlow 2 is installed, an **Autoglow 2** button next to Wi-Fi opens its web interface.
* **SUIT Keyboard** (experimental, off until switched on): A Gboard-style dark on-screen keyboard for the whole desktop, in every app, the lock screen and system dialogs. It opens when you tap a text field (never for the mouse) or swipe up from the bottom edge, on the touched screen, and lifts the window so the field stays visible. English QWERTY and German QWERTZ (globe key), digits on the top letter row by long-press (or a number row; password fields always get one), two symbol pages, number, phone and PIN pads that open by themselves for such fields, key preview, long-press accents with slide-to-pick, double-tap Shift for Caps Lock, Backspace that repeats and then deletes words, space-bar drag to move the cursor, and a floating mode you can drag anywhere. **Swipe typing** like Gboard: glide a finger over the letters of a word (English and German, about 160,000 and 205,000 words) and it is typed with its space; the strip above the keys shows the word live as you glide and offers the next best ones after, tap one to swap it in, and Backspace right after takes the word back. It learns words you type twice and the ones you pick, and stays off in password fields. **Typing aids** while tapping, each with its own switch: word suggestions and next-word predictions above the keys, autocorrect at the space or punctuation after a misspelt word (Backspace right after it brings back what you typed), and a capital at the start of each sentence. **Technician mode** (a key on the docked keyboard) switches to a full PC keyboard to service the machine without a real one: Esc, F1–F12, Tab, Ctrl, Alt, AltGr, Super, Menu, PgUp/PgDn and arrows (Fn for Home, End and Ins), sticky modifiers (tap, double-tap to lock, or hold), real key codes so shortcuts and Alt+Tab work, legends that follow the system layout (US or German), one-tap shortcut chips (copy, paste, undo, Alt+Tab, Alt+F4 and more) and a touchpad (tap to click, two fingers to scroll or right-click), and it stays open until hidden; it ends when the screen locks. **Snippets**: texts and commands you set in SUIT, typed with one tap from the keyboard's toolbar. Its own **SUIT Keyboard** page (from Essentials, or the gear key on the keyboard) switches it on and sets it up live: number row, symbol hints, flat or tiled keys, the technician mode key, languages, height and floating width, window lift, a fixed screen, the edge swipe, the lock screen, swipe typing, word suggestions, autocorrect, sentence capitals, key preview, long-press delay, the space-bar cursor, Backspace word deletion and the snippets.
* **Performance Profile**: Locks CPU governors to high-performance mode to minimize dart detection latency.
* **Display Keepalive & Auto-Login**: Bypasses screen blanking, sleep timeouts, and login password prompts.

---

### 3. Autodarts Setup
The official Autodarts v2 console, embedded and sized to fit, plus install and maintenance tools.

<div align="center">
  <img src="docs/assets/screenshots/03-autodarts-setup.png" alt="Autodarts Setup" width="700">
</div>

* Everything from the Autodarts console in one page: board info and sign-in, run as a service, start / stop / reset / calibrate, cameras, resolution, FPS, standby time and detection speed.
* The console scales its font to the window, so every section is visible without scrolling.
* **Tools and Maintenance**: restart the console, and reinstall or uninstall Autodarts.

---

### 4. Camera Focus Tool
Optical calibration wizard to achieve razor-sharp focus across all 3 Autodarts cameras.

* **Sweet-Spot HUD**: Projects a green target reticle directly onto the furthest double ring wire.
* **2.5x Magnifier Lens**: Live zoomed view centered on the sweet spot for fine optical lens adjustments.
* **Sharpness Score Meter**: Normalized 0–100 score gauge with real-time peak tracking and focus trend indicators.
* **Audio Tone Guidance**: Modulates pitch dynamically as focus improves, allowing you to focus lenses while standing at the board without looking at the screen.

Also in the browser, without installing anything: the [Camera Focus web tool](https://iterathor.github.io/SUIT/) (any computer with the cameras plugged in).

---

### 5. Camera Optimizer (HBV cameras)
One-click image calibration for HBV cameras, found under **Camera Tools**.

| Model | USB ID | What the optimizer sets |
|---|---|---|
| HBV OV2710 | `0bdc:2710` | exposure, 1× sensor gain + matched digital gain, MJPEG quality |
| HBV OV9732 | `0bdc:8088` | exposure, matched sensor gain, MJPEG quality |
| HBV IMX179 | `1e45:8025` | exposure, matched gain (UVC controls only; its JPEG quality is fixed in the firmware) |

* **Resolution first**: pick the resolution before you start (every size all cameras offer, Autodarts' current one preselected). If the cameras can't stream it cleanly together, the run stops and suggests a lower one; applying switches Autodarts to it.
* **One click**: stops Autodarts, calibrates every camera against the empty board, matches them, and starts Autodarts again (about 2 minutes).
* **Hidden camera controls**: longest flicker-free exposure at 1× sensor gain, matched digital gain, low sharpening, and a high MJPEG quality picked by a bandwidth check across all cameras. About twice as visible darts in Autodarts' difference image on the reference rig.
* **Stays applied**: the `suit-camera-keeper` user service writes the settings before Autodarts opens the cameras and re-applies them after restarts and standby. Nothing is flashed; settings live in camera RAM.
* **Fine-tuning** afterwards on the **Camera Controls** page, with "Reset to calibrated" and a brightness check.
* **Before and after** comparison per camera, and **Restore original settings** to undo everything.
* **Try it first** in the browser: the [Camera Optimizer preview](https://iterathor.github.io/SUIT/camera-optimizer/) runs on three simulated cameras.

Hidden settings are only used on a known HBV model with a verified firmware build, after you confirm that model once; other cameras of a known model get their standard controls calibrated. A saved profile is never applied to a different camera plugged into the same port. Profiles live in `~/.config/hbvcal`.

<p align="center">
  <img src="docs/assets/screenshots/07-camera-before-after.png" alt="Camera Optimizer before (left) and after (right)" width="420">
</p>

---

### 6. Camera Controls
Live view and every setting of each camera, for any UVC camera, found under **Camera Tools**.

* **Every control** grouped by Exposure / Tone / Detail / Color / Stream; on confirmed HBV cameras also JPEG quality and sensor gain.
* **Keep these settings**: per camera, re-applied by the `suit-camera-keeper` service before Autodarts opens the cameras and after every restart or standby.
* **Presets**: save the settings of all cameras under a name (e.g. day / evening light) and load them in one tap.
* **Live view** that never takes a camera away from Autodarts: while Autodarts runs, it shows Autodarts' own picture.

---

### 7. Screen & Touch Manager
Kiosk mode, display rotation that keeps touchscreens aligned, and a tablet as a wireless screen. The page is a hub with **Kiosk Mode** and **In-Page Controls** (section 8), **Wireless Screen** (an Android or iOS tablet as the screen) and **Display Rotation with Touch Fix**.

<div align="center">
  <img src="docs/assets/screenshots/05-screen-touch.png" alt="Screen and Touch Manager" width="700">
</div>

**Display Rotation with Touch Fix**: GNOME rotates displays fine on its own, but it often ties a USB touchscreen to no display at all. The touch then spans every screen and does not turn with its display.
The page is a picture, with few words:
* Your screens as they are arranged. Tap one, then tap the little monitor that stands like yours (upright, turned right, upside down, turned left). GNOME asks to keep each rotation and goes back after 20 s; screens to the right of or below it move along, so the layout stays connected.
* The hand button **Touch on this screen** ties the touchscreen to the picked screen in GNOME's own touchscreen setting (`org.gnome.desktop.peripherals.touchscreen` `output`). GNOME then turns and places the touch with that screen in every orientation and layout: also when the other screen turns, and after a rotation made in GNOME Settings. A new choice stays only once you tap **Yes** within 15 s, so a touch that lands on the wrong screen goes back by itself. With a single screen, the touchscreen is tied to it without asking.
* Without the GUI: `suit display` lists displays and touchscreens, `suit display --tie VENDOR:PRODUCT CONNECTOR|auto` and `suit display --rotate CONNECTOR 0-3`.
* Older SUIT versions turned the touch with a fixed udev matrix (`/etc/udev/rules.d/99-suit-touch.rules`); SUIT moves that setting to GNOME once and removes the rule and its login autostart.

**Wireless Screen** uses a tablet as the screen of the PC, also with no monitor connected. The wizard shows one simple screen at a time:
1. **Start**: one button, 1920 x 1200 by default (**Change** offers iPad and Android sizes). Start stays off without a free video port or internet. After you confirm, SUIT turns a free video port into a virtual screen (own EDID, dracut, kernel args via `grubby`; the rescue boot entry stays without it, kernel updates keep it) and installs [Sunshine](https://github.com/LizardByte/Sunshine) from its COPR with low-latency settings (KMS capture, software x264 `zerolatency`, LAN only, firewall ports). The desktop no longer blanks, locks or sleeps.
2. **Restart**: one button (asks first, save your work); SUIT opens the wizard again after the login.
3. **Connect**: QR codes for the free Moonlight app, then tap this PC in Moonlight; SUIT shows the PIN field as soon as Moonlight asks and tells you exactly what went wrong.
4. **Done**: open Moonlight → this PC → **Desktop**. It shows whether the tablet is connected, can switch to the tablet only, offers **Match my tablet** with the size the tablet asked for, and warns when the PC is on Wi-Fi. Settings: same picture or extended desktop with a monitor (the `suit-wireless-screen` user service), Sharp or Smooth picture, hide the cursor while streaming, tablet size, **Check my setup** (checklist with **Fix it**), add another tablet, **Copy details**, and **Remove everything**.

Without the GUI: `suit wireless-screen --remove` undoes everything (safe to run twice); `suit wireless-screen --help` lists the other options (`--status`, `--check --fix`, ...).

The picture is encoded by the processor (software H.264). Moonlight on iOS sends mouse input, not multi-touch.

---

### 8. Fullscreen Kiosk Mode
Run Autodarts as a dedicated full-screen appliance with customized browser controls. Found under **Screen & Touch Manager**.

<div align="center">
  <img src="docs/assets/screenshots/06-kiosk-controls.png" alt="Fullscreen Kiosk Mode with In-Page Controls" width="560">
</div>

* Pick a screen, switch **Kiosk** on: it shows a page fullscreen right away and again at every login. With a single screen that is all there is.
* **In-Page Controls** (its own page under Screen & Touch Manager): a built-in Chromium extension adding Power, Restart, Exit and Board Configuration buttons directly into the Autodarts header, and an optional dartboard light button for WLED, Tasmota or Shelly devices, with an On / Off test.

**Kiosk screens and scenes**: every screen can be a kiosk screen. With two or more, one is the **main screen**, where apps, dialogs and the top bar stay and you control everything (most likely the touchscreen), and the others show the pages. The main screen can be a kiosk too; its page gets the In-Page Controls, and **Exit** closes it until you tap **Start** (or log in again). An older "Start on Login" kiosk becomes the main screen's kiosk screen with the same page.
* **The stage** draws your screens as they stand, each showing what it shows now; the main screen (GNOME's primary display, where apps open) is tagged Main. Tap a screen for its panel: the **Kiosk** switch, the speaker (sound is off unless you turn it on, so only one page calls the scores), ⋮ → Make main screen, and the page it shows, picked from pictures: Autodarts, this PC's board to follow (its id comes from the Autodarts config), AutoGlow Studio, AutoGlow Dashboard, pages used before, or **Other…**.
* **Scenes** are tiles. A scene is a page per kiosk screen: the tile draws each kiosk screen with its page, and a screen's panel changes its page in the scene showing now. Tap a tile to show that scene, or use its button in GNOME's power menu, next to the Autodarts and AutoGlow buttons. **New scene** starts a copy of the scene shown now and asks for its pages; a tile's ⋮ menu changes its pages without showing it, renames or deletes it. Pages change in place, without restarting the browser (through the small SUIT Kiosk Screen browser extension and `suit kiosk-host`).
* **Sign in** once: a normal browser window opens on the main screen. Log in to your pages, close the window, and every kiosk screen restarts with that login, including screens added later.
* Nothing opens on a kiosk screen: the `kiosk-screens@suit` shell extension keeps each page fullscreen on its screen and moves any other window, dialog or popup to the main screen. When a TV is switched off, its page is minimized instead of covering the main screen, and comes back with the TV.
* The same from a terminal: `suit kiosk-screens` lists them; `on`/`off CONNECTOR`, `main CONNECTOR`, `scene NAME`, `page CONNECTOR URL` (in the scene shown now) and `signin`.
