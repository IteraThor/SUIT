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

Already installed? Use the **Update** button in SUIT.

---

## Uninstalling SUIT for Fedora

To remove SUIT completely:

```bash
cd SUIT && ./uninstall.sh
```
*(Use `./uninstall.sh --purge` to also delete saved camera and screen settings.)*

---

## What SUIT does

### Main Menu
A big, touch-friendly menu with every tool, live status, links to the community and a one-tap **Update** button.

<div align="center">
  <img src="docs/assets/screenshots/01-main-dashboard.png" alt="SUIT Main Menu" width="700">
</div>

---

### System
Sets up the PC as a dart machine. **Apply All** on the **Essentials** tab does the important things in one go: the screen stays on, the PC logs in by itself, it runs at full speed for faster dart detection, and the browser and video drivers get installed. The **Touchscreen** and **Extras** tabs have optional tweaks, such as a bigger top bar for touch, a cleaner desktop and faster boot.

<div align="center">
  <img src="docs/assets/screenshots/02-system-tweaks.png" alt="System settings" width="700">
</div>

**SUIT Keyboard** (optional, off by default): an on-screen keyboard like on a phone. It opens when you tap a text field, works in English and German, and supports swipe typing and word suggestions. Technician mode turns it into a full PC keyboard with a touchpad, so you can service the machine without a real keyboard.

---

### Autodarts
The Autodarts console in one page: sign in, start and stop, calibrate, and set up the cameras. You can also install, update or remove Autodarts here.

<div align="center">
  <img src="docs/assets/screenshots/03-autodarts-setup.png" alt="Autodarts setup" width="700">
</div>

---

### Camera Tools
* **Camera Focus**: helps you turn each lens until it is sharp. A score and a sound tell you when you got it right, so you can focus while standing at the board. Also works [in the browser](https://iterathor.github.io/SUIT/) without installing anything.
* **Camera Optimizer**: one click makes HBV cameras (OV2710, OV9732, IMX179, F2655HD) see darts better. It uses your board as the color chart to tune brightness, contrast, colors and sharpness, and falls back to the camera's own look where that does not improve it. It takes about 4 minutes, keeps the settings after restarts, and can be undone at any time.
* **Camera Controls**: a live view and every setting of each camera. Save settings as presets (for example day and evening) and load them with one tap.

<p align="center">
  <img src="docs/assets/screenshots/07-camera-before-after.png" alt="Camera Optimizer before (left) and after (right)" width="420">
</p>

---

### Screen & Touch

<div align="center">
  <img src="docs/assets/screenshots/05-screen-touch.png" alt="Screen and Touch" width="700">
</div>

* **Display Rotation**: turn a screen and make the touch follow it, so tapping always hits the right spot.
* **Wireless Screen**: use an Android tablet or iPad as the screen, with the free Moonlight app. A step-by-step wizard sets everything up and can remove it again.
* **Kiosk Mode**: show Autodarts (or any page) fullscreen, right after the PC starts. With several screens, each can show its own page, and you can switch between saved layouts ("scenes") with one tap.
* **In-Page Controls**: adds Power, Restart and Exit buttons to the Autodarts page, plus an optional button for your board light (WLED, Tasmota or Shelly).

<div align="center">
  <img src="docs/assets/screenshots/04-kiosk.png" alt="Kiosk Mode with scenes" width="560">
  <img src="docs/assets/screenshots/06-kiosk-controls.png" alt="In-Page Controls" width="560">
</div>
