# Touchscreen experience: what users complain about, and what SUIT could do

Small study, 2026-12-02. Question: what problems and wishes do people report online when they use a
touchscreen on Linux (and on Windows), and which of them could SUIT fix or soften with tweaks?

Method: web search across bug trackers (GNOME, KDE, Mozilla, Launchpad, freedesktop), distro forums
(Fedora, Ubuntu, Arch, EndeavourOS, KDE Discuss, GNOME Discourse), kiosk communities (Home Assistant,
Raspberry Pi, Volumio, Balena) and Microsoft/vendor forums (Microsoft Q&A, Tech Community, Eleven Forum,
Dell, HP, MSI). Most reports are anecdotes, not surveys; dates are given where the post had one. Each item
ends with what SUIT already does and what it could do. Sources are listed at the end.

## Linux: the complaints, most frequent first

### 1. No reliable right-click by touch

The most common complaint by far. Long-press opens a context menu in some apps and does nothing in others.

- Fedora 44 / GNOME, July 2026: long-press does nothing in Text Editor, Nautilus (empty area), LibreOffice
  and system dialogs such as the Wi-Fi password field. GNOME's "Simulated Secondary Click" only works with a
  mouse, not with touch. The user asks for a setting or an extension.
- Kubuntu 25.10 / Plasma, Oct 2025: "no way to right-click by touch", asks for long-press = right-click.
- GNOME Wayland (EndeavourOS): long-press fails on the desktop and in Nautilus; the Desktop Icons NG
  extension was blocking it.
- KDE closed the request for a compositor-wide long-press right-click: the compositor can't know what the app
  wants, so each app has to do it itself. The GNOME extension "Right-Click for Touch Screen" only works on X11.
- Older bug: after a long-press, every short tap acted as a right-click (stuck state).

**SUIT today:** nothing. **Could do:** a "right-click" key on the SUIT Keyboard (or a small top-bar button):
the next tap is sent as a right-click. GNOME Shell can create a virtual pointer device (the same mechanism the
keyboard uses for keys), so this works on Wayland where the X11 extension doesn't. Effort M, needs a
prototype to see how apps take a synthetic click at the tap position.

### 2. Accidental gestures, and no way to turn them off

- GNOME Discourse, Jan 2026: a large infrared touch monitor registers fingers that hover, so multi-finger
  gestures fire by accident during presentations. The user asks for a setting or CLI switch; a GNOME
  team member answers that none exists in Mutter or the Shell. The only route is the "Disable Gestures"
  extension.
- Plasma: three-finger touch swipes keep triggering desktop edit mode (several bugs, 2024); gestures can't be
  reassigned (bug 462935 and duplicates). KDE developers call the default gesture set haphazard.
- Chromium kiosks (Raspberry Pi, Volumio, Balena, NVIDIA Jetson forums): accidental **pinch zoom** and
  **swipe back** are the standard kiosk complaints. `--disable-pinch` is the reported fix for zoom. For
  swipe-back, `--overscroll-history-navigation=0` is the obvious flag, but one Balena user reports it did not
  stop sideways swipes on a touchscreen. A Chrome extension ("No More Gestures") is the fallback.

What GNOME 51 has (checked in the shell's code on the dev PC): 3-finger swipe up = Overview, 3-finger swipe
sideways = workspaces, bottom-edge drag = keyboard, and **top-edge drag = leave fullscreen**, active whenever
the focused window is fullscreen (Chromium in kiosk).

**SUIT today:** the SUIT Keyboard manages the bottom-edge drag. **Could do:** one switch "Block accidental
gestures": turn off the 3-finger swipes and the top-edge unfullscreen drag in the touch-scaling extension, and
add `--disable-pinch` (+ the overscroll flag, tested) to the kiosk / chromium.conf flags. Both Chromium flags
exist in the installed Chromium 158. Effort S. Highest value for Autodarts screens next to a board.

### 3. Stuck in fullscreen, no way out by touch

The other side of #2. KDE bug 488152 (2024): users get stuck in fullscreen with touch only and ask for an exit
gesture. Chromium-discuss: "exit Chromium with just a touch screen" in kiosk.

**SUIT today:** kiosk controls via the Chromium extension. **Could do:** if #2 blocks the top-edge drag, keep a
deliberate way out: a long-press in a corner, or the existing controls. Worth checking that Kiosk Mode always
has one on a touch-only machine.

### 4. On-screen keyboard: missing, not showing up, not complete

- Many GNOME/Ubuntu bugs: the keyboard doesn't appear in Firefox, Qt, Electron (Signal, VSCodium), some
  GTK 4 apps, Flatpak/Snap apps, or when focus arrives by keyboard (GNOME 46, 2024).
- Fedora 2026: the keyboard differs per app (Terminal gets Ctrl keys, others don't), no way to choose.
- Plasma 2025: no usable keyboard at all; Plasma Keyboard still in progress.
- Wishlist from a GNOME Shell developer: bigger keys, a full-width keyboard with every key.

**SUIT today:** largely solved by the SUIT Keyboard (swipe typing, technician mode with modifier keys,
keep-open lock, bottom-edge open). **Could do:** check the known failure cases on .211 (Flatpak app, an
Electron app, focus by keyboard) and make sure the keyboard can always be opened by hand when an app
doesn't ask for it.

### 5. Touch lands on the wrong screen

The classic multi-monitor problem: touch spreads over the whole desktop, or goes to the main screen.
libinput assumes the touchscreen covers all screens (Arch Wiki); the mapping is lost when the panel is
re-plugged (KVM switch). Several Launchpad bugs.

**SUIT today:** solved (touchscreen mapping by connector, follows rotation, handles unplugged panels).
**Could do:** nothing new; the same problem is big on Windows (see below), so it's a selling point.

### 6. Scrolling selects text, or doesn't scroll

Dragging a finger selects text instead of scrolling in terminals (Konsole, GNOME Terminal on Wayland),
Sublime Text, SoftMaker Office, older Firefox; Firefox on X11 needs `MOZ_USE_XINPUT2=1`. Plasma's app
launcher doesn't scroll properly by touch (2025).

**SUIT today:** runs Wayland, where GTK 4 and Chromium scroll fine. **Could do:** little; the affected apps
aren't SUIT's main use. If Firefox is ever offered, set `MOZ_USE_XINPUT2=1` for X11 sessions.

### 7. Menus and windows that are hard to handle by finger

- Ubuntu, Feb 2025: menus close when the finger lifts (users want tap to open, tap to pick); tiling and window
  resizing don't respond to touch. Multi-file selection on the desktop is broken on Wayland.
- GNOME Shell developer's wishlist: popup menus that open on tap, bigger panel and bigger popup menu items,
  easier window resizing, window titles and close buttons always shown in the Overview.
- Drag-and-drop by touch is broken in some GTK apps and in Firefox web pages; Ubuntu reported it fixed in
  24.04.2.

**SUIT today:** bigger text, top bar, window buttons and minimize/maximize (Touchscreen tab). **Could do,
small:**
- Bigger popup menu items in the top bar (Quick Settings, calendar) in the touch-scaling extension's CSS,
  same sizes as the top bar setting.
- Wider resize border: `org.gnome.mutter draggable-border-width` (10 px now) to ~20-24 px so windows can be
  resized by finger. One gsetting.

### 8. No feedback that a touch landed

A GNOME Shell developer's wishlist asks for touch indicators "like Windows" and a busy indicator (with touch
there is no mouse spinner). On slow hardware users tap twice.

**SUIT today:** nothing. **Could do:** optional small fading circle at each touch in the touch-scaling
extension; measure its cost on .211 first. Effort S.

### 9. Ghost touches and "touch acts like a mouse"

- Infrared frames register fingers that are close but not touching (Discourse 2026).
- Cheap panels show up twice: as a touchscreen and as a mouse. When the mouse half sends input, the desktop
  acts as if a mouse was used (cursor appears, on-screen keyboard hides, no long-press). The same symptom on
  Windows is "touch screen acts like a mouse" (Microsoft Q&A). The dev PC's wch.cn panel has such a mouse
  interface (event8); whether it fires is not checked yet.

**SUIT today:** nothing. **Could do:** a touch test page that draws each finger and counts touch vs. mouse
events; from it, an "ignore the mouse half" fix (a udev rule with `LIBINPUT_IGNORE_DEVICE`) and, for panels
that are offset, a 4-point calibration (`LIBINPUT_CALIBRATION_MATRIX`). Effort M.

### 10. Waking the screen by touch

Kiosk users (Home Assistant on Raspberry Pi): the screen doesn't wake on touch without a mouse, or the first
touch both wakes the screen and presses whatever is under the finger.

**SUIT today:** power settings control blanking; GNOME wakes on touch. **Could do:** check on .211 whether
the waking tap also reaches Autodarts (it could press a button in a game). If it does, swallow the first
touch after the screen wakes in the touch-scaling extension.

### Less relevant for SUIT

- Touch in games / Wine / XWayland is turned into mouse input, sometimes offset (Steam, Wine bugs).
- Hover-only menus and tooltips on web pages stay open after a tap (sticky hover). A web page problem.
- Tablet mode / auto-rotation / portrait layouts (Framework 12, convertibles). SUIT runs on fixed monitors.

## Windows: the complaints

| Problem users report | What they do about it |
|---|---|
| Touch keyboard doesn't pop up on a desktop PC with a touch monitor (a USB keyboard is plugged in), stops working in Windows 11 kiosk mode, or appears only after several taps (MSI calls it a known issue) | Settings → Time & language → Typing → Touch keyboard → "Show the touch keyboard" = Always; check the "Touch Keyboard and Handwriting Panel" service; tap the taskbar keyboard icon |
| Touch dies after sleep: "HID-compliant touch screen" missing or Code 10 in Device Manager (Dell XPS, HP, many) | Disable/enable or uninstall + rescan the device after every wake; turn off "Allow the computer to turn off this device"; old panels may only have Windows 7-10 drivers |
| Touch goes to the wrong monitor after a reboot or sleep (Windows re-enumerates the HID devices; USB adapters make it worse) | Tablet PC Settings → Setup (some users say it's hard to find in Windows 11), re-plug the USB cable, Extended display mode. No official fix |
| Touch acts like a mouse on the main monitor | Disable/enable the HID touch device (comes back) |
| Tablet Mode is gone in Windows 11; only automatic on 2-in-1s, and that sometimes fails (HP Envy x360) | No toggle exists |
| Accidental edge swipes in kiosks (Start, notifications, widgets) | Settings → Bluetooth & devices → Touch (left and right edge separately, 3/4-finger gestures); policy `AllowEdgeSwipe` = 0. The 3/4-finger switch does not stop pinch zoom |
| Calibration offset | Tablet PC Settings → Calibrate / Reset |

What Windows users get that Linux users ask for: press-and-hold right-click in every app, touch indicator
circles, per-edge gesture switches. What Linux with SUIT does better: touch mapping that survives replugging
and sleep, a keyboard that always shows up and has every key, and no mouse-fallback driver mess for HID
panels (Linux uses the generic multitouch driver).

## Shortlist for SUIT

Ranked by how often users hit it × how well it fits SUIT's Autodarts use × effort.

| # | Tweak | Answers complaint | Effort |
|---|---|---|---|
| 1 | **Block accidental gestures**: no 3-finger swipes, no top-edge unfullscreen, Chromium no pinch zoom / swipe back; keep a deliberate kiosk exit | #2, #3 | S |
| 2 | **Right-click key** on the SUIT Keyboard / top bar (next tap = right-click) | #1 | M |
| 3 | **Touch test page** (dots per finger, touch vs. mouse counts), then mouse-half fix and calibration from it | #9, #5 | M |
| 4 | **Bigger top-bar menus + wider resize border** (Touchscreen tab, uses existing sizes) | #7 | S |
| 5 | **Tap feedback circles** (optional) | #8 | S |
| 6 | **First-touch-after-wake check** (swallow it if it reaches the game) | #10 | S, needs test first |
| 7 | **Keyboard edge cases** (Flatpak, Electron, focus by keyboard) re-checked on .211 | #4 | S |
| — | Windows: a help page or `.reg` + PowerShell "touch pack" with the table above | Windows | S |

Before building #1, test on .211 with a real finger: the top-edge drag in kiosk, and whether
`--overscroll-history-navigation=0` really stops swipe-back on a touchscreen (one Balena report says it
didn't). .211 and .110 were offline during this study.

## Sources

Linux
- [Touch screen secondary/right click inconsistent between apps (Fedora Discussion, 2026)](https://discussion.fedoraproject.org/t/touch-screen-secondary-right-click-inconsistent-between-apps/197548)
- [Plasma touchscreen experience needs some touch-ups (KDE Discuss, 2025)](https://discuss.kde.org/t/plasma-touchscreen-experience-needs-some-touch-ups/40599)
- [Why do touchscreens on Linux/Ubuntu have issues? (Ubuntu Discourse, 2025)](https://discourse.ubuntu.com/t/why-do-touchscreens-on-linux-ubuntu-have-issues/55522) and [page 2](https://discourse.ubuntu.com/t/why-do-touchscreens-on-linux-ubuntu-have-issues/55522?page=2)
- [Feature: Turn off/customize touch gestures in settings (GNOME Discourse, 2026)](https://discourse.gnome.org/t/feature-turn-off-customize-touch-gestures-in-settings/33801)
- [Touch ideas for GNOME (verdre, GNOME wiki)](https://wiki.gnome.org/verdre/TouchIdeas)
- [KDE bug 488152: touch gestures should be customizable / stuck in fullscreen](https://bugs.kde.org/show_bug.cgi?id=488152), [KDE bug 403806 (long-press right-click)](https://bugs.kde.org/show_bug.cgi?id=403806), [KDE bug 483291 (gestures trigger edit mode)](https://bugs.kde.org/show_bug.cgi?id=483291), [KWin: default gesture assignments](https://invent.kde.org/plasma/kwin/-/work_items/188)
- [GNOME 42 Wayland touchscreen issues (EndeavourOS)](https://forum.endeavouros.com/t/gnome-42-wayland-touchscreen-issues/29481), [Right-Click for Touch Screen extension](https://extensions.gnome.org/extension/1248/right-click-support-for-touch-screen), [Long pressing stays sticky (Launchpad)](https://bugs.launchpad.net/ubuntu/+source/gnome-shell/+bug/1768012)
- On-screen keyboard: [GNOME Shell #6015 (Electron)](https://gitlab.gnome.org/GNOME/gnome-shell/-/issues/6015), [GNOME Shell #3120](https://gitlab.gnome.org/GNOME/gnome-shell/-/issues/3120), [Launchpad 1914103 (Firefox, Qt)](https://bugs.launchpad.net/bugs/1914103), [Flatpak typing (GNOME Discourse)](https://discourse.gnome.org/t/typing-doesnt-register-with-on-screen-keyboard-when-using-flatpaks/18562)
- Mapping: [Arch Wiki: Touchscreen](https://wiki.archlinux.org/title/Touchscreen), [Arch Wiki: Calibrating Touchscreen](https://wiki.archlinux.org/title/Calibrating_Touchscreen), [Launchpad 1777182](https://bugs.launchpad.net/bugs/1777182)
- Scrolling: [Touchscreen scrolling in GNOME Terminal selects text](https://bugs.launchpad.net/ubuntu/+source/gnome-terminal/+bug/1928260), [Mozilla 1207700 (XInput2)](https://bugzilla.mozilla.org/show_bug.cgi?id=1207700), [Mozilla 1438107](https://bugzilla.mozilla.org/show_bug.cgi?id=1438107)
- Drag and drop: [GTK #2649](https://gitlab.gnome.org/GNOME/gtk/-/issues/2649), [Mozilla 1781142](https://bugzilla.mozilla.org/show_bug.cgi?id=1781142)
- Kiosk: [Disable pinch-to-zoom in Chromium (Pine64)](https://forum.pine64.org/showthread.php?tid=4793), [Volumio: disable pinch zoom](https://community.volumio.com/t/how-can-i-disable-pinch-zoom-on-chromium-display-rasp-pi-3-d/5501), [Balena: disable left swipe on Chromium](https://forums.balena.io/t/how-to-disable-left-swipe-on-chromium/368877), [NVIDIA: remove gestures from Chromium kiosk](https://forums.developer.nvidia.com/t/how-to-remove-the-gestures-from-chromium-while-running-in-kiosk-mode/266323), [Exit Chromium with just touch screen](https://groups.google.com/a/chromium.org/g/chromium-discuss/c/yMgSGr1bA0I), [Home Assistant: kiosk with touch display (wake on touch)](https://community.home-assistant.io/t/kiosk-mode-for-raspberry-pi-with-touch-display/821196?page=9), [TouchKio](https://github.com/leukipp/touchkio)
- Games: [Wine bug 57601 (touch offset)](https://list.winehq.org/archives/list/wine-bugs@list.winehq.org/thread/FISGY4OAQJNTBCXRNAP5I52WH2SPKKYF)

Windows
- [Touch keyboard intermittently fails to appear (MSI)](https://www.msi.com/faq/faq-12460), [Windows 11 kiosk: keyboard not showing (Microsoft Q&A)](https://learn.microsoft.com/en-us/answers/questions/1357007/in-windows-11-kiosk-mode-on-screen-keyboard-is-not), [Enable and disable the touch keyboard (Microsoft)](https://support.microsoft.com/en-US/windows/hardware/input-devices/enable-and-disable-the-touch-keyboard-in-windows)
- [Touchscreen stops working with Code 10 after sleep (Tech Community)](https://techcommunity.microsoft.com/discussions/windows11/windows-11-touchscreen-stops-working-with-code-10-after-waking-up-from-sleep/4555750), [HID-compliant touch screen driver missing after sleep](https://techcommunity.microsoft.com/t5/windows-11/hid-compliant-touch-screen-driver-missing-now-touch-screen-doesn/m-p/3206273), [Dell XPS 13 touch not working](https://dell.com/community/en/conversations/xps/touch-screen-not-working-on-win-11-xps-13-9310/647f975ef4ccf8a8dea52eb2)
- [Touch on a different screen after sleep (Eleven Forum)](https://www.elevenforum.com/t/touchscreen-gestures-on-different-screen-after-sleep-awake.25112/post-453071), [Touch not mapped on proper monitor (StarTech)](https://community.startech.com/t/touch-input-not-mapped-on-proper-monitor/880), [Touch acts like a mouse (Microsoft Q&A)](https://learn.microsoft.com/en-us/answers/questions/1519198/how-to-fix-touch-screen-that-acts-like-a-mouse-on), [Multiple touch displays (Dell)](https://www.dell.com/support/kbdoc/en-us/000132341/windows-8-e-10-problemi-di-funzionalit%C3%A0-del-touchscreen-con-pi%C3%B9-display-touch?lang=en)
- [Envy x360 tablet mode problem (HP)](https://h30434.www3.hp.com/t5/Notebook-Video-Display-and-Touch/Envy-x360-Windows-11-Tablet-mode-problem/td-p/8421369)
- [Disable swipe up for Start (Microsoft Q&A)](https://learn.microsoft.com/en-us/answers/questions/1867236/disable-swipe-up-for-start-menu-windows-11), [Turn off touch gestures (Microsoft Q&A)](https://learn.microsoft.com/en-us/answers/questions/1258054/how-to-turn-off-touch-gestures-in-windows-10-11-(d), [Disable edge swipe (Intuiface)](https://support.intuiface.com/hc/en-us/articles/24875354537244-Disable-Edge-Swipe-Gestures-on-Windows), [Kiosk touch options (Dell)](https://dell.com/support/kbdoc/en-gp/000137096/how-to-disable-touch-options-when-setting-up-kiosk-mode-on-dell-touch-enabled-windows-10-computers)
