# Discord Phoenix Launcher

![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)

A desktop app that lets you use the new **Discord Phoenix** client today.

**Developer:** GHOST
**GitHub:** [github.com/punisher-303](https://github.com/punisher-303)

## Overview

Discord Phoenix is the next desktop client from Discord. At the moment, it is open only to Nitro subscribers. **Discord Phoenix Launcher** gives any Discord user on Windows, macOS, or Linux access to the official Phoenix client right away.

## Features

- **Phoenix for everyone** — gets the latest official Phoenix build from Discord and sets it up for you. No Nitro needed.
- **Simple start** — one switch and one button. The app prepares Phoenix, points your Discord launcher at it, and starts it.
- **Three systems** — Windows x64, macOS (Apple silicon and Intel), and Linux x64.
- **Quick undo** — pick **Legacy** and press **Launch** to return to the standard Discord client.
- **Backup first** — your current client is saved before any change. The app checks the backup before it restores it.
- **Private** — a single small app. No installer, no account, no tracking.

## How To Use

1. Fully close Discord. Check the system tray too.
2. Download the file for your system from the GitHub Releases page.
3. Choose **Phoenix** and press **Launch**.
   - The first run downloads Phoenix. This can take a minute.
4. To go back, choose **Legacy** and press **Launch**. Your saved client is restored and started.

## Downloads

| System | File name |
|---|---|
| Windows 10/11 (64-bit) | `Discord Phoenix Launcher-windows-x64.exe` |
| macOS (Apple silicon) | `Discord Phoenix Launcher-macos-arm64` |
| macOS (Intel) | `Discord Phoenix Launcher-macos-x64` |
| Linux (64-bit) | `Discord Phoenix Launcher-linux-x64` |
| Checksums | `SHA256SUMS.txt` |

Windows (PowerShell):

```powershell
& ".\Discord Phoenix Launcher-windows-x64.exe"
```

macOS and Linux:

```bash
chmod +x "Discord Phoenix Launcher-linux-x64"
./"Discord Phoenix Launcher-linux-x64"
```

You need the Discord desktop app already installed.

## System Support

| Feature | Windows x64 | macOS (arm64 / x64) | Linux x64 |
|---|---|---|---|
| Phoenix without Nitro | Yes | Yes | Yes |
| Launcher switch to Phoenix | Yes | Yes | Yes |
| Restore Legacy client and launcher | Yes | Yes | Yes |
| Start the client | Yes | Yes | Yes |

macOS and Linux use the native Phoenix build. Windows also applies a small startup fix, so Phoenix opens without the early access check.

## Good To Know

- Keep the `backup/` folder beside the app. **Legacy** needs it to bring back your client and launcher settings.
- Free up a few GB of disk space. Phoenix installs as a second version, and your current client is copied to the backup.
- When Discord ships a newer Phoenix build, just press **Launch** again. If the app cannot handle a build safely, it stops with *Unrecognized client version* and changes nothing.
- Your normal Legacy Discord stays as it is. You can move between both clients at any time.
- This app is not linked to Discord Inc. and is not approved by Discord Inc.

## Build It Yourself

You need Rust stable (edition 2024). On Ubuntu or Debian, install these libraries first:

```bash
sudo apt-get install -y pkg-config libssl-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
  libx11-dev libx11-xcb-dev libxcb1-dev libxcb-randr0-dev \
  libxcb-shm0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
  libfontconfig1-dev libfreetype-dev libvulkan1
```

Then run:

```bash
cargo test
cargo build --release
```

Cargo writes the app to `target/release/discord-phoenix-launcher` (`discord-phoenix-launcher.exe` on Windows). Rename the file to `Discord Phoenix Launcher.exe` if you want the release name. GitHub Actions builds all four targets on each `v*` tag and names the files `Discord Phoenix Launcher-...`.

- Windows needs MSVC Build Tools.
- macOS needs Xcode Command Line Tools.

## Contact

Questions or ideas? Open an issue on [GitHub](https://github.com/punisher-303).

## License

MIT © 2026 GHOST
