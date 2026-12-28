<div align="center">

# Kite

**A lightweight, non-intrusive launcher & Dynamic Island widget hub for Windows.**

**English** · [简体中文](./README.zh-CN.md)

[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11-0078D4?style=flat-square)](https://github.com/amor16/Kite)
[![Stack](https://img.shields.io/badge/Built%20with-Rust%20%2B%20Win32%20%2B%20WebView2-dea584?style=flat-square)](https://github.com/amor16/Kite)
[![Release](https://img.shields.io/badge/Release-v0.1.0-10b981?style=flat-square)](https://github.com/amor16/Kite/releases)

</div>

---

**Kite** replaces Windows `Win+S` (and optionally the Start Menu) with a fast, modular desktop overlay—without ever injecting into `explorer.exe` or patching system shells. Press `Win+S` and it glides out; exit Kite and Windows immediately returns to its exact native behavior.

> Why **Kite**? Like a kite floating close to the breeze on a single light thread, it stays quiet as a single-file native process and pulls up your apps, controls, and widgets the moment you need them.

<p align="center">
  <img src="./docs/assets/screenshots/app-dark-en.png" alt="Kite v0.1.0 — Dark Theme (English)" width="100%" />
</p>

---

## Screenshots

<table>
  <tr>
    <td align="center" width="50%">
      <img src="./docs/assets/screenshots/app-light-zh.png" alt="Light Theme" width="100%" />
      <br /><sub><b>Light Theme</b> — Clean cool-cloud surface</sub>
    </td>
    <td align="center" width="50%">
      <img src="./docs/assets/screenshots/app-bauhaus-zh.png" alt="Bauhaus Theme" width="100%" />
      <br /><sub><b>Bauhaus Theme</b> — Warm paper, crisp 1.5px borders &amp; index markers</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="./docs/assets/screenshots/app-library-zh.png" alt="Widget Library" width="100%" />
      <br /><sub><b>Widget Library</b> — Enable &amp; drag between Dynamic Island and Side Docks</sub>
    </td>
    <td align="center" width="50%">
      <img src="./docs/assets/screenshots/app-calendar-zh.png" alt="Calendar &amp; To-Do Popover" width="100%" />
      <br /><sub><b>Calendar &amp; To-Do</b> — Integrated schedule, lunar calendar &amp; tasks</sub>
    </td>
  </tr>
</table>

---

## Features

### Launcher & Window Switching
- **Instant `Win+S` Takeover**: Uses a low-level keyboard hook with delayed Win-key forwarding so `Win+S` opens Kite cleanly without triggering Windows Search or the Start Menu, while keeping `Win+E`, `Win+D`, `Win+Tab`, and all other Win combos intact.
- **Optional Start Menu Replacement**: Opt-in setting to open Kite on single `Win` key tap or taskbar Start button click—fully reversible at any time without modifying system binaries or policies.
- **Pinned Groups & All Apps**: Organize Start Menu apps into draggable groups, launch in batch, toggle Administrator launch mode with explicit confirmation, and search installed apps or the web from the top capsule bar.
- **Minimized Tray Quick-Restore**: Quickly view and restore running tray apps directly from the bottom bar.

### Dynamic Island & Modular Widgets
Enable only what you need in the **Widget Library**, then drag widgets freely between the **Top Dynamic Island** (up to 6 capsules) and the **Left / Right Dock Columns**:

| Widget | Description |
| :--- | :--- |
| **Calendar & To-Do** | Integrated week/month calendar with multi-calendar support (including Lunar), recurring events, and task checklist. |
| **System Control Center** | Native controls for screen brightness, master volume/mute, Wi-Fi scan & connect, Bluetooth devices, keep-awake, battery status, and Do Not Disturb. |
| **Music Player** | Multi-source media controls via Windows SMTC (play/pause, skip, seek bar, cover art, volume, shuffle/repeat, and source switching). |
| **System Monitor** | Real-time CPU load, base frequency, core count, memory usage, and live upload/download network speeds via Win32 APIs (with optional Argus quick-launch detection). |
| **Clipboard History** | Live system clipboard tracking with HEX color swatch preview, pinning, filtering, and one-click copy. |
| **Countdown & Milestones** | End-of-day countdown (minute-precision EOD time) and date-based milestones that dynamically track days remaining or elapsed. |
| **Scratchpad** | Instant plain-text scratchpad for snippets and notes with live line/character counts and one-click copy. |

### Notifications, Themes & Localization
- **Non-Focus Notification Capsule**: Compact bottom notification pill powered by Windows `UserNotificationListener` & tray flash aggregation—never steals keyboard focus and respects Do Not Disturb.
- **3 Crafted Themes**: **Dark**, **Light**, and **Bauhaus** (plus automatic **Follow System** light/dark switching).
- **System-First Language**: Automatically follows your Windows display language on first launch (**English** by default; switches automatically to **Simplified Chinese** on Chinese Windows), with manual override anytime.

---

## Installation

### Option 1: Prebuilt Release (Recommended)
1. Download the latest `kite.exe` from [GitHub Releases](https://github.com/amor16/Kite/releases).
2. Run `kite.exe` directly—no installer or external runtime required (uses the built-in Windows Edge WebView2 runtime).

### Option 2: Build & Install from Source

**Prerequisites**:
- Windows 10 / 11 (x64) with Microsoft Edge WebView2 Runtime (preinstalled on Windows 11)
- [Rust toolchain](https://rustup.rs/) (stable)
- [Node.js](https://nodejs.org/) 20+

**One-command build & local install** (builds `ui-topbar`, compiles single-file `kite.exe`, creates a Start Menu shortcut, registers standard user autostart, and launches Kite):

```powershell
git clone https://github.com/amor16/Kite.git
cd Kite
.\scripts\install.ps1
```

**Manual build only**:

```powershell
cd ui-topbar
npm install
npm run build
cd ..
cargo build --release
```

The standalone executable is generated at `target\release\kite.exe` with the frontend bundled inside.

**Uninstall**:

```powershell
.\scripts\uninstall.ps1            # Keeps user data in %APPDATA%\Kite
.\scripts\uninstall.ps1 -PurgeData # Removes binary, autostart, shortcut, and all local data
```

---

## Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Win + S` | Toggle Kite launcher overlay (default trigger) |
| `Win` *(optional)* | Toggle Kite when **Replace Start Menu** is enabled in Settings |
| `Esc` | Dismiss active popover or hide Kite |
| `Alt + F4` | Exit Kite and immediately restore native Windows shortcuts |

---

## Project Structure

```text
Kite/
├── Cargo.toml                 # Rust host (windows crate 0.58 + webview2-com, LTO + strip)
├── build.rs                   # Embeds ui-topbar/dist into the single release executable
├── src/
│   ├── main.rs                # Win32 window host, message loop & WebView bridge
│   ├── hook.rs                # Reversible Win+S / optional Win-tap keyboard & mouse hooks
│   ├── apps.rs / pins.rs      # Start Menu app scanner & pinned group persistence
│   ├── controls.rs            # Brightness, audio, Wi-Fi, Bluetooth, battery & keep-awake
│   ├── smtc.rs                # Windows SMTC multi-source media integration
│   ├── sysmon.rs              # Native Win32 CPU, RAM, network speed & Argus detection
│   ├── clipboard.rs           # Live clipboard monitor
│   ├── notify_toast.rs        # Bottom non-focus Direct2D notification capsule
│   ├── settings.rs            # Local settings & standard HKCU Run autostart
│   └── topbar_webview.rs / pinned_webview.rs
├── ui-topbar/                 # React 19 + TypeScript + Tailwind CSS v4 frontend
│   └── src/
│       ├── components/        # TopCapsuleBar, PinnedGrid, AllAppsList, WidgetDockColumn, widgets/*
│       ├── stores/            # Preferences, widget layout & widget data stores
│       ├── styles/            # Dark / Light / Bauhaus theme tokens
│       └── lib/               # i18n, calendar systems, motion presets
└── scripts/
    ├── install.ps1            # Build & install to %LOCALAPPDATA%\Kite
    └── uninstall.ps1          # Clean uninstall script
```

---

## Non-Intrusive Design Principles

Kite strictly avoids invasive shell hacks:
- Runs purely as a standalone user-mode process.
- Never injects into, patches, or restarts `explorer.exe`, `StartMenuExperienceHost`, or `SearchHost`.
- Never alters Windows Group Policy or disables system features via registry locks.
- Closing Kite releases all hooks immediately—`Win+S` and the native Start Menu return as if Kite was never there.

---

## Documentation

Design notes, technical benchmarks, and architecture docs are located in [`docs/`](./docs/).
- [Chinese README (简体中文)](./README.zh-CN.md)
