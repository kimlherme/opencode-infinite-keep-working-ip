# OpenCode Infinite

> **Patched snapshot — Rune 2.65.0 (branch `rune-2.65.0`).**
> Upstream v2.65.0 with the keep-working-ip fixes ported: a burned/unchanged exit is probed
> instead of skipped, a failed rotation keeps the current address when it still answers, and
> WARP registers the new device before tearing the live tunnel down (with `/reg` backoff and a
> fallback to the previous profile) and drops gate streams whenever the tunnel stops, which is
> what prevents `ECONNREFUSED` during automatic rotation. Full diff in
> `keep-working-ip-2.65.0.patch`; CI artifact `opencode-desktop-linux-x64-2.65.0-keep-ip`.

OpenCode Infinite keeps an OpenCode chat working when the free-tier allowance runs out. Instead of showing a visible `continue`, it changes the exit IP, checks the new route on a disposable session, and resumes the same conversation.

There are **two desktop versions**. They share the same engine and the same recovery behaviour; they differ in how the window is built.

| | **Rune** (native) | **Electron** (classic) |
|---|---|---|
| Shell | Rust, drawn by `rune` | Chromium + Electron |
| Install | setup with in-app updates (Windows), one portable executable (Linux) | one-click installer (Windows), AppImage (Linux) |
| Current | **2.64.0** | **2.64.0** (release v2.64.0) |
| Package | [OpenCode Infinite (Rune) Setup.exe](https://gitlab.com/api/v4/projects/88367491/packages/generic/opencode-infinite/2.64.0/OpenCode-Infinite-Rune-Setup.exe) | [OpenCode Infinite.exe](https://gitlab.com/api/v4/projects/88367491/packages/generic/opencode-infinite-desktop/2.64.0/OpenCode-Infinite.exe) |
| Unpacked | about 500 MB | about 1 GB |
| Terminal launchers | not shipped with it | [OpenCode Infinite.bat](https://gitlab.com/jekooo/opencode-infinite/-/raw/main/OpenCode%20Infinite.bat?inline=false), [opencode-infinite.sh](https://gitlab.com/jekooo/opencode-infinite/-/raw/main/opencode-infinite.sh?inline=false) |
| Guide | [docs/versions/rune.md](docs/versions/rune.md) | [docs/versions/electron.md](docs/versions/electron.md) |

Both versions talk to the same CLI sidecar and use the same connection modes, so a fix in the engine lands in both.

## Quick start

| I want… | Use… |
|---|---|
| The small, fast desktop app | **Rune**, run [OpenCode Infinite (Rune) Setup.exe](https://gitlab.com/api/v4/projects/88367491/packages/generic/opencode-infinite/2.64.0/OpenCode-Infinite-Rune-Setup.exe) |
| The Electron app with its own installer | **Electron desktop**, run [OpenCode Infinite.exe](https://gitlab.com/api/v4/projects/88367491/packages/generic/opencode-infinite-desktop/2.64.0/OpenCode-Infinite.exe) |
| A single file that runs in a terminal | [OpenCode Infinite.bat](https://gitlab.com/jekooo/opencode-infinite/-/raw/main/OpenCode%20Infinite.bat?inline=false) on Windows or [opencode-infinite.sh](https://gitlab.com/jekooo/opencode-infinite/-/raw/main/opencode-infinite.sh?inline=false) on Linux |
| To continue a chat after a free-tier limit | either desktop with **Auto** enabled |

Verify a download against `SHA256SUMS` before running it.

## What's new in 2.64.0

- **Reinforced WARP for restrictive networks (opt-in)**: a new switch in Settings, WARP section. It fixes WARP dropping on some Wi-Fi networks (more Cloudflare endpoints, a safer tunnel MTU, faster failover). It is off by default, so nothing changes until you turn it on; then turn WARP off and on again.
- **Rune is updated to upstream d17a7119**: the native shell takes the upstream changes to the window, sessions and file views.

Full notes: [release v2.64.0](https://gitlab.com/jekooo/opencode-infinite/-/releases/v2.64.0).

## Documentation

- [Repo map](docs/repo-map.md) — every top-level path, and which version it belongs to.
- [Rune version](docs/versions/rune.md) — install, the bottom bar, settings, troubleshooting.
- [Electron version](docs/versions/electron.md) — the installer, the terminal launchers, platforms.
- [Build from source](docs/build.md) — both versions, from one checkout.
- [Releases and update feeds](docs/releases.md) — why some files live at the repository root.

## Contents of the release

Each app is one file: click its name to download it, then run it. GitLab stores the files with dashes instead of spaces.

| System | File | Version |
|---|---|---|
| Windows 10/11 x64 (installer, updates itself) | [**OpenCode Infinite (Rune) Setup.exe**](https://gitlab.com/api/v4/projects/88367491/packages/generic/opencode-infinite/2.64.0/OpenCode-Infinite-Rune-Setup.exe) | Rune **2.64.0** |
| Linux x64 | [**OpenCode Infinite (Rune)**](https://gitlab.com/api/v4/projects/88367491/packages/generic/opencode-infinite/2.64.0/OpenCode-Infinite-Rune) | Rune **2.64.0** |
| Windows 10/11 x64 | [**OpenCode Infinite.exe**](https://gitlab.com/api/v4/projects/88367491/packages/generic/opencode-infinite-desktop/2.64.0/OpenCode-Infinite.exe) | Electron **2.64.0** |
| Linux x64 | [**OpenCode Infinite.AppImage**](https://gitlab.com/api/v4/projects/88367491/packages/generic/opencode-infinite-desktop/2.64.0/OpenCode-Infinite.AppImage) | Electron **2.64.0** |
| Windows (terminal) | [**OpenCode Infinite.bat**](https://gitlab.com/jekooo/opencode-infinite/-/raw/main/OpenCode%20Infinite.bat?inline=false) | launcher |
| Linux (terminal) | [**opencode-infinite.sh**](https://gitlab.com/jekooo/opencode-infinite/-/raw/main/opencode-infinite.sh?inline=false) | launcher |
| macOS 13+ Apple Silicon | [`opencode-desktop-mac-arm64.app.tar`](https://gitlab.com/api/v4/projects/88367491/packages/generic/opencode-infinite/2.60.31/opencode-desktop-mac-arm64.app.tar) | Electron **2.2.32** (previous release) |
| macOS 13+ Intel | [`opencode-desktop-mac-x64.app.tar`](https://gitlab.com/api/v4/projects/88367491/packages/generic/opencode-infinite/2.60.31/opencode-desktop-mac-x64.app.tar) | Electron **2.2.32** (previous release) |

The Rune setup for Windows installs per user into `%LOCALAPPDATA%\Programs\OpenCode Rune`, with Start menu and desktop shortcuts. Rune for Linux is a portable executable: the first start unpacks the app into `~/.local/share/rune-opencode-portable` and every start after that opens it directly. The Electron installer for Windows installs per user without asking anything and opens the app. The AppImage runs as it is (`chmod +x` first). Both apps update themselves: Rune from `latest-rune.yml`, Electron from `latest.yml` (Windows) and `latest-linux.yml` (Linux).

macOS builds need a Mac to compile, so this release has none; the macOS Electron 2.2.32 above still works. Neither app is code-signed: verify the SHA-256 in `SHA256SUMS` before running it.

## Terminal launchers (legacy)

From before Rune existed: one file, no installation, the same recovery engine. `OpenCode Infinite.bat` is the Windows launcher, `opencode-infinite.sh` the Linux one; both pull in the normal OpenCode CLI themselves. The last build of each, and the Electron installer from that same release line, still work:

| System | File | Version |
|---|---|---|
| Windows | [`OpenCode Infinite.bat`](https://gitlab.com/jekooo/opencode-infinite/-/raw/main/OpenCode%20Infinite.bat?inline=false) | latest, from the repository |
| Linux | [`opencode-infinite.sh`](https://gitlab.com/jekooo/opencode-infinite/-/raw/main/opencode-infinite.sh?inline=false) | latest, from the repository |
| Windows 10/11 x64 (previous Electron installer) | [`OpenCode-Infinite-Desktop.exe`](https://gitlab.com/api/v4/projects/88367491/packages/generic/opencode-infinite/2.60.31/OpenCode-Infinite-Desktop.exe) | Electron **2.2.32** (previous release) |

See [docs/versions/electron.md](docs/versions/electron.md#terminal-launchers) for the install commands.

## Security and privacy

Nothing is collected and nothing is phoned home. The app talks to the model providers you configure and, when a limit is hit, to the tunnel you picked. Credentials stay on disk in the OpenCode profile (`auth.json`, `service.json`) and are never sent anywhere else.

## Credits

- **jeko** — project author and maintainer.
- **Richard-NDC** — the Rune desktop integration, the shared recovery engine, provider fixes and releases.
- **S1lent** — the Windows terminal launcher.

Built around [OpenCode](https://github.com/anomalyco/opencode); the native shell is built on `rune`.

## License

MIT. See [LICENSE](LICENSE).
