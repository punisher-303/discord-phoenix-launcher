# Changelog

All notable changes to Discord Phoenix Launcher are listed in this file.
Each release uses only its own version section as the GitHub release description.

## [1.0.3] - 2026-12-21

### Added
- Nothing in this release.

### Changed
- App version raised to `1.0.3`.

### Fixed
- Legacy mode can be selected and launched again after Phoenix mode: restoring the original startup check only reverts the patch bytes and no longer replaces the whole `Discord.exe`, and Legacy no longer needs a Phoenix install to launch.
- Switching to Legacy now clears a stale `install-state/handoff.toml` and points `install-state/app.toml` at the Legacy build; switching to Phoenix points `install-state/phoenix.toml` at the Phoenix build.
- Equicord for Phoenix now stays installed across Legacy switches and Phoenix restarts: the load-config flag is repaired on Phoenix launch if `version.dll` is present, and the plugin button shows `PATCH` when Equicord cannot load.
- Launcher GitHub update check now finds release files whose names use dots instead of spaces (`Discord.Phoenix.Launcher-windows-x64.exe`).
- Launcher update errors are shown in the activity log, and a current build logs `Launcher is up to date (vX)`.
- Windows update restart script uses full system paths for `tasklist` and `find`.

### Removed
- Nothing in this release.

## [1.0.2] - 2026-12-20

### Added
- Windows executable embeds the app logo as its icon (task manager, taskbar, file explorer).

### Changed
- App version raised to `1.0.2`.
- Release workflow finds the version in `Cargo.toml` automatically; the version input is removed.

### Fixed
- Command bar status now follows the selected Discord client: switching between Legacy and Phoenix changes the status text (`Phoenix active`, `Legacy active`, or the matching not-installed message), and a running client is shown as running (`Phoenix running · PID …` or `Legacy running`).
- Equicord plugin status is now checked live (file present and non-empty) and refreshes every couple of seconds, so a deleted or damaged plugin flips the button from `REPATCH` to `PATCH`.

### Removed
- Nothing in this release.

## [1.0.1] - 2026-12-19

### Added
- Equicord plugins strip in the main window with one patch button for the selected client.
  - Phoenix selected: `PATCH PHOENIX` installs Equicord-2 (the Equicord Phoenix loader) for Discord Phoenix.
  - Legacy selected: `PATCH LEGACY` installs normal Equicord for Legacy Discord.
  - The button shows the state of the selected client: `PATCH` for a clean client and `REPATCH` when Equicord is already installed.
  - The button is disabled with a short message when the selected client is not installed or busy.
- Activity log messages and notices for the Equicord install: progress text, installer download, patch result, and errors.

### Changed
- Release workflow is started by hand only (`workflow_dispatch`). It is no longer triggered by pushing to `main`, pushing a tag, or opening a pull request.
- Release workflow asks for the version number only (for example `1.0.0`) and adds the `v` prefix for the tag. The version field has no default value and must be typed in.
- GitHub release description is now taken from the matching version section of `src/CHANGELOG.md` instead of GitHub generated notes.
- App version raised to `1.0.1`.

### Fixed
- Nothing in this release.

### Removed
- Automatic release triggers from the Release workflow.

## [1.0.0] - 2026-12-19

### Added
- Self-update system: checks GitHub Releases, downloads the new launcher in the background, shows a progress bar in the window, and shows a `RESTART` button when the update is ready. The app does not restart by itself.
- SHA-256 checksum check of the downloaded launcher update against `SHA256SUMS.txt`.
- Safe update apply step: waits for the launcher to exit, backs up the old exe as `.old`, moves the new exe in, and restores the old exe if the move fails.
- 3D game-menu style depth for the interface: raised mode cards, command bar, LAUNCH button, activity panel, update strip, RESTART button, and Instagram button, with shadows, glow, gradients, lips, and press shift.
- Green update progress bar when the update reaches 100% and is ready to restart.
- Release workflow that builds and publishes the Windows, Linux, and macOS files with `SHA256SUMS.txt`.

### Changed
- Rebranded the app as Discord Phoenix Launcher (developer GHOST) with new icon, window title, exe name, README, and LICENSE.
- Classic cyberpunk theme in near-black slate with amber accent, flat panels, Segoe UI and Consolas fonts.
- Activity log alignment and text sizes cleaned up: fixed time column, even gaps, and readable line height.
- Launcher version set to `1.0.0`.

### Fixed
- Activity log rows no longer look misaligned between the time column, tag bar, and message text.
- Update progress bar no longer stays amber at 100%; it turns green when the update is ready.

### Removed
- Original app name, branding, and repository traces.
- Unwanted build and local files from git with `.gitignore` rules (`/update/`, `*.old`, `/.freebuff/`, and existing rules).
