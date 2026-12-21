<div align="center">

```
██████╗ ██╗  ██╗ ██████╗ ███████╗███╗   ██╗██╗██╗  ██╗
██╔══██╗██║  ██║██╔═══██╗██╔════╝████╗  ██║██║╚██╗██╔╝
██████╔╝███████║██║   ██║█████╗  ██╔██╗ ██║██║ ╚███╔╝
██╔═══╝ ██╔══██║██║   ██║██╔══╝  ██║╚██╗██║██║ ██╔██╗
██║     ██║  ██║╚██████╔╝███████╗██║ ╚████║██║██╔╝ ██╗
╚═╝     ╚═╝  ╚═╝ ╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝╚═╝  ╚═╝
```

### **DISCORD PHOENIX LAUNCHER** `// GHOST`

**Switch between Legacy Discord and Discord Phoenix in one click — with built-in Equicord patching, verified self-updates, and zero Nitro lock-in.**

[![Version](https://img.shields.io/badge/version-1.0.3-f59e0b?style=for-the-badge&labelColor=0d1117)](src/CHANGELOG.md)
[![License: MIT](https://img.shields.io/badge/license-MIT-38bdf8?style=for-the-badge&labelColor=0d1117)](LICENSE)
[![Platforms](https://img.shields.io/badge/platforms-Win%20%7C%20macOS%20%7C%20Linux-22c55e?style=for-the-badge&labelColor=0d1117)](#downloads)
[![Built with Rust](https://img.shields.io/badge/Rust-2024-e2e8f0?style=for-the-badge&logo=rust&logoColor=white&labelColor=0d1117)](#build-it-yourself)

<br/>

<img src="assets/screenshot.png" alt="Discord Phoenix Launcher UI" width="440" />

*One clean control surface: toggle Legacy/Phoenix, see live client status, patch Equicord, and watch the timestamped activity log.*

</div>

---

## Why This Exists

Discord's next-gen **Phoenix** desktop client is currently gated behind early access / Nitro. **Discord Phoenix Launcher** removes the friction: it pulls the official Phoenix build directly from Discord, manages your launcher state safely, lets you inject **Equicord** plugins, and rolls back to **Legacy** Discord whenever you want — all inside a fast, single-binary Rust GUI.

---

## What's Inside

| Module | What It Does |
| :--- | :--- |
| **Dual-Mode Switcher** | Flip between **Legacy** (standard client) and **Phoenix** (patched client) with raised 3D mode cards and live running status (`Legacy running` / `Phoenix running · PID …`). |
| **Equicord Plugins Strip** | One-button plugin manager that tracks the selected client in real time (`PATCH` on clean installs, `REPATCH` when active) — **Equicord-2** for Phoenix, standard **Equicord** for Legacy. |
| **Live Activity Log** | Monospace timestamped feed recording every restore, switch, launch, update check, and plugin patch as it happens. |
| **Safe Rollback & Backups** | Saves your current client before making changes and clears stale `handoff.toml` / updates `app.toml` and `phoenix.toml` cleanly when switching modes. |
| **Verified Self-Updater** | Checks GitHub Releases in the background, verifies downloads against `SHA256SUMS.txt`, shows a progress bar (turns green at 100%), and waits for you to click **RESTART**. |
| **Zero Bloat & Private** | No installer, no accounts, no telemetry. One standalone executable with an embedded app icon. |

---

## Quick Start

1. **Close Discord completely** (check the system tray / menu bar too).
2. Grab the build for your OS from the **Releases** page.
3. Run the launcher, choose **Phoenix**, and hit **`▶ LAUNCH`**.
   - First launch downloads the official Phoenix build (give it a minute).
4. Optional: click **`PATCH`** / **`REPATCH`** in the **Equicord Plugins** strip to install or refresh Equicord for the selected client.
5. Want the standard client back? Select **Legacy** and press **`▶ LAUNCH`** — your saved client and launcher state are restored automatically.

---

## Downloads

| Platform | Release Binary |
| :--- | :--- |
| **Windows 10/11 (x64)** | `Discord Phoenix Launcher-windows-x64.exe` |
| **macOS (Apple Silicon)** | `Discord Phoenix Launcher-macos-arm64` |
| **macOS (Intel)** | `Discord Phoenix Launcher-macos-x64` |
| **Linux (x64)** | `Discord Phoenix Launcher-linux-x64` |
| **Integrity Checksums** | `SHA256SUMS.txt` |

> **Note:** The updater also recognizes dot-separated release names such as `Discord.Phoenix.Launcher-windows-x64.exe`. Make sure the standard Discord desktop app is already installed before running.

<details>
<summary><b>Launch from terminal</b></summary>

**Windows (PowerShell):**
```powershell
& ".\Discord Phoenix Launcher-windows-x64.exe"
```

**macOS / Linux:**
```bash
chmod +x "Discord Phoenix Launcher-linux-x64"
./"Discord Phoenix Launcher-linux-x64"
```
</details>

---

## Platform Matrix

| Capability | Windows x64 | macOS (arm64 / x64) | Linux x64 |
| :--- | :---: | :---: | :---: |
| Phoenix without Nitro | ✅ | ✅ | ✅ |
| Switch launcher to Phoenix | ✅ | ✅ | ✅ |
| Restore Legacy client & state | ✅ | ✅ | ✅ |
| Live client status & activity log | ✅ | ✅ | ✅ |
| Equicord patching (`PATCH` / `REPATCH`) | ✅ | ✅ | ✅ |
| SHA-256 verified self-updater | ✅ | ✅ | ✅ |

macOS and Linux run the native Phoenix build directly. Windows also applies a minimal startup check patch so Phoenix opens without early-access gating, and reverts only the patch bytes when restoring Legacy.

---

## Good to Know

- **Keep the `backup/` folder** next to the launcher — Legacy mode uses it to safely restore your client and settings.
- **Disk space:** Plan for a few GB free; Phoenix installs alongside your existing client.
- **New Discord builds:** When Discord ships a newer Phoenix update, just press **`LAUNCH`** again. If a build isn't recognized safely, the launcher stops with *Unrecognized client version* and leaves your files untouched.
- **Equicord persistence:** On Windows, the load-config flag is automatically repaired on Phoenix launch when `version.dll` is present, and status refreshes live so missing or damaged plugin files flip the button back to **`PATCH`**.
- **Disclaimer:** This project is independent and is not affiliated with, endorsed by, or sponsored by Discord Inc.

---

## Build It Yourself

Requires **Rust stable (edition 2024)**.

- **Windows:** MSVC Build Tools
- **macOS:** Xcode Command Line Tools
- **Ubuntu / Debian:**
  ```bash
  sudo apt-get install -y pkg-config libssl-dev \
    libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
    libx11-dev libx11-xcb-dev libxcb1-dev libxcb-randr0-dev \
    libxcb-shm0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
    libfontconfig1-dev libfreetype-dev libvulkan1
  ```

Build and test:

```bash
cargo test
cargo build --release
```

Output binary: `target/release/discord-phoenix-launcher` (`.exe` on Windows).

---

## Changelog & Releases

All version history lives in [`src/CHANGELOG.md`](src/CHANGELOG.md). Current release: **`v1.0.3`**.

---

<div align="center">

**Crafted by `GHOST`** · [GitHub](https://github.com/punisher-303)

Licensed under [MIT](LICENSE) © 2026 GHOST

</div>
