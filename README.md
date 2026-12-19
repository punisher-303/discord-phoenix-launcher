# Discord Phoenix Launcher

**Developer:** GHOST — [github.com/punisher-303](https://github.com/punisher-303)

Use Discord's new Phoenix client today, with no early access wait.

Discord Phoenix is Discord's next-generation desktop client. It is currently in early access for Nitro subscribers. **Discord Phoenix Launcher** lets any Discord user on Windows, macOS and Linux try the official Phoenix client now.

## Features

- **Early Phoenix access.** The launcher downloads Discord's official Phoenix client and prepares it for you. You do not need Nitro.
- **One click.** The launcher finds the latest Phoenix build, switches your Discord launcher to Phoenix, and starts it.
- **Cross-platform.** Works on Windows x64, macOS (Apple silicon and Intel) and Linux x64.
- **Easy rollback.** Switch to **Legacy** and press **Launch** to get your normal Discord client back.
- **Safe.** Your original client is backed up first. The launcher checks the backup before it restores it.
- **Private.** One small desktop app. No installer, no account, no telemetry.

## How to Use

1. Close Discord completely, including the system tray icon.
2. Download the file for your system from the releases page.
3. Select **Phoenix** and press **Launch**.
   - The first start downloads the latest Phoenix build. This can take a moment.
4. To go back, select **Legacy** and press **Launch**. The launcher restores your original client from the backup.

## Download

| Platform | File |
|---|---|
| Windows 10/11 x64 | `discord-phoenix-launcher-windows-x64.exe` |
| macOS Apple silicon | `discord-phoenix-launcher-macos-arm64` |
| macOS Intel | `discord-phoenix-launcher-macos-x64` |
| Linux x64 | `discord-phoenix-launcher-linux-x64` |
| Checksums | `SHA256SUMS.txt` |

Windows:

```powershell
.\discord-phoenix-launcher-windows-x64.exe
```

macOS and Linux:

```bash
chmod +x discord-phoenix-launcher-linux-x64
./discord-phoenix-launcher-linux-x64
```

You must have the Discord desktop app installed first.

## Platform Support

| | Windows x64 | macOS (arm64 / x64) | Linux x64 |
|---|---|---|---|
| Get Phoenix early | Yes | Yes | Yes |
| Switch launcher to Phoenix | Yes | Yes | Yes |
| Restore Legacy client and launcher | Yes | Yes | Yes |
| Start the client | Yes | Yes | Yes |

On macOS and Linux, the launcher uses the native Phoenix build. On Windows, it applies the startup fix so Phoenix opens without the early access check.

## Notes

- Keep the `backup/` folder next to the app. **Legacy** needs it to restore your original client and launcher settings.
- Make sure you have a few gigabytes of free disk space. Phoenix is installed as a separate version, and your original client is backed up first.
- If Discord releases a newer Phoenix build, press **Launch** again. The launcher handles the new build. If it finds a build it cannot prepare safely, it stops with *Unrecognized client version* and changes nothing.
- Your Legacy Discord install stays untouched. You can switch between both clients at any time.
- Not affiliated with or endorsed by Discord Inc.

## Build From Source

You need Rust stable (edition 2024). On Ubuntu or Debian, install the GUI and TLS libraries first:

```bash
sudo apt-get install -y pkg-config libssl-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
  libx11-dev libx11-xcb-dev libxcb1-dev libxcb-randr0-dev \
  libxcb-shm0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
  libfontconfig1-dev libfreetype-dev libvulkan1
```

```bash
cargo test
cargo build --release
```

The binary is written to `target/release/discord-phoenix-launcher` (`discord-phoenix-launcher.exe` on Windows). Windows needs MSVC Build Tools. macOS needs Xcode Command Line Tools. GitHub Actions builds and publishes all four targets on every `v*` tag.

## License

[MIT](LICENSE) © 2026 GHOST — [github.com/punisher-303](https://github.com/punisher-303)
