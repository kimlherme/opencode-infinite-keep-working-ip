# Rune version

The Rune desktop is the native shell: the window, the tabs, the menus and the Infinite bar are drawn by Rust (`rune`), and the OpenCode engine runs beside it as a bundled CLI sidecar on the loopback interface. There is no Chromium and no Electron runtime.

- Current: **2.64.0**.
- Windows: `OpenCode-Infinite-Rune-Setup.exe` (installer with in-app updates; about 500 MB installed).
- Linux: `opencode-rune-linux-x64` (202 MB, portable).
- macOS: not built; it needs a Mac to compile.
- Unpacked it is roughly one third of the Electron build, with the same engine and the same connection modes.

Looking for the Electron app instead? See [Electron](electron.md).

## Install

1. Download the file for your system from the [latest release](https://gitlab.com/jekooo/opencode-infinite/-/releases/permalink/latest).
2. Run it: on Windows `OpenCode-Infinite-Rune-Setup.exe` installs the app per user into `%LOCALAPPDATA%\Programs\OpenCode Rune` with Start menu and desktop shortcuts; on Linux `chmod +x opencode-rune-linux-x64` and then `./opencode-rune-linux-x64`.

The Linux file carries the whole app: the window, the CLI sidecar, Tor and the WARP tunnel. The first start unpacks them into `~/.local/share/rune-opencode-portable/<version>`, which takes a few seconds; every start after that opens the app straight away. Nothing is installed system-wide and no administrator rights are needed. The app then copies the CLI into its data folder and starts it; that sidecar is what answers on the loopback interface.

Updates: the app checks `release/opencode/desktop-rune/latest.json` on `main` of this repository (ten seconds after launch, then every ten minutes, and from **About › Check for updates**). When it names a newer version, the update button opens that version's release page, where you download the new executable and can check it against `SHA256SUMS`. The app does not replace itself: the portable build unpacks each version into its own folder, so the new file simply starts next to the old one. `latest-rune.yml` is the same information in readable form. The builds are not code-signed, so the updater does not require a signature; it only trusts this repository over HTTPS.

The Windows build is not code-signed, so SmartScreen may warn on the first run. Check the SHA-256 in `SHA256SUMS` before choosing **More info › Run anyway**.

## The bottom bar

The bar under the prompt is the whole network control. Every button reports what it did in the status line, and a mode that cannot connect says why instead of pretending.

| Button | What it does |
|---|---|
| **Auto** | Tries WARP, Psiphon and Lantern in that order (the routes whose new IP resets the free limit) and uses the first that connects; Direct when none does. While Auto is picked, a route that runs out of clean IPs hands over to the next one. The bar keeps showing **Auto**. |
| **WARP** | Built-in WARP tunnel: new registration, new exit IP, no driver and no admin rights. |
| **Tor** | Starts the bundled Tor on the loopback SOCKS/HTTP ports and routes OpenCode through it. |
| **Proxy** | Free HTTP proxy list, or your own `host:port` entries. Dead entries are skipped. |
| **SOCKS5** | Your SOCKS5 servers, exposed to OpenCode through a local HTTP bridge. |
| **Psiphon** | Starts the bundled Psiphon core; a rotation is a new core on another region. Requests wait at a local gate while it restarts. |
| **Lantern** | Starts the bundled Lantern engine; a rotation is a fresh engine on another server. Requests wait at a local gate while it restarts. |
| **URnetwork** | A hosted proxy that exits through a member's home connection; the free account is created on first use and a rotation replaces the proxy. Requests wait at a local gate while it changes. |
| **Mullvad** / **Windscribe** | Rotates locations through the installed client. |
| **None** | Direct connection; stops every tunnel the app started. |
| **Fewer** | Collapses the mode row to one line. |
| **Status** | Current mode, exit IP and what the engine is doing. |
| **Change IP** | One press, same route, a new exit address. Keeps the chat and the sign-in, tests the new address on a temporary chat, and keeps rotating while the free model still answers "limit". A mode you picked by name stays that mode: when it runs out of clean addresses the message says so and nothing else changes. Only **Auto** moves on to the next route. On **None** there is no IP to change, so it says so (under Auto it searches for a route again). |
| **Auto-rotate** | On by default. After a free limit, tries new IPs on a temporary chat until one answers, then resumes the chat. Same rule as Change IP: it stays on the mode you picked, and only Auto moves to another route. |
| **Settings** | Everything below. |

Clicking a different mode while one is connecting is safe: the newest click wins and the stale attempt reports `superseded`.

## Changing the IP

**Change IP** finishes by testing the new address on a temporary chat with the free model. An address that still answers "limit" is spent, so the next one is tried, up to **Attempts** (15 by default, 15 to 50 in Settings). Used IPs are remembered and are not handed back immediately.

A mode picked by name is never swapped for another one behind your back. **Auto** is the only choice that moves between routes, in the order WARP, Psiphon, Lantern. Tor, URnetwork and the free proxy list change the IP but did not reset the free limit in testing, so Auto skips them; they still work when picked by name.

## Settings

The settings window opens at **960 × 760** and remembers whatever size you drag it to. It is not tied to the size of the main window, so it stays readable on a large display.

- **Basic** — auto-rotate, attempts, full detail.
- **Advanced** — WARP engine (`client`, `builtin`, `auto`), custom proxies, rotate URL, SOCKS5 list, used IPs, VPN locations by country code.
- **Personalization** — color scheme, theme, zoom, background image and opacity, reduced motion, dialog size.
- **About** — version, update check.

Values are normalized when saved: a country code is two letters or empty, a proxy is trimmed and deduplicated, a rotate URL must be `http(s)`, a SOCKS entry becomes `socks5://host:port`, and attempts are clamped to 15–50. What the engine reads back is what the window showed.

## Prompt presets

`/preset` opens a picker of saved prompt text — jailbreak text, tone rules, standing instructions. The active preset is sent ahead of every message and stays out of the transcript, so it behaves like a per-message system prompt on any provider. Entries are stored locally and can be added, edited or removed from the picker.

## Auto JB (custom AGENTS.md profile)

**Auto JB** in the bottom bar is a different, separate mechanism from prompt presets above: a
toggle for an extra set of *project* instructions, apart from the workspace's own AGENTS.md. No
jailbreak text ships with it — only the mechanism (a toggle, an editor, presets) — and three
things can feed it:

- **Default** sends nothing, unless this checkout has `agents/default.md` at the repository root
  — when it does, that file's content is what "Default" sends.
- **Bundled presets** are every other `.md` file under that same repository `agents/` folder,
  shared by both desktops (Rune and Electron read the same files). Add, rename or remove one and
  rebuild to change the list; they cannot be deleted from the dialog.
- **Your own presets** come from two places: type instructions into the dialog and click **Save
  preset**, or drop a `.md` file into `<data>/agents-md/custom/` on this machine — shown in the
  dialog, never shared, never committed to this repository.

Turning it off clears the file the sidecar reads, so nothing is sent even though the setting stays
configured; turning it back on needs no restart.

## Files and settings

| What | Where |
|---|---|
| App data, sessions, sidecar copy | `%APPDATA%\rune-opencode\` (Windows), `~/.local/share/rune-opencode/` (Linux) |
| Infinite settings and history | `infinite.json`, `infinite/infinite-history.json` in that folder |
| Appearance and dialog size | `infinite/infinite-look.json` |
| Auto JB toggle, active content, saved presets | `agents-md.json` in that folder |
| Auto JB: your own dropped-in `.md` presets | `agents-md/custom/` in that folder |
| Providers and API keys | the OpenCode config directory (`opencode.json`, `auth.json`) |
| Sidecar connection details | `service.json` in the OpenCode config directory |

`auth.json`, `service.json` and the WARP registration contain credentials. Do not paste them into a bug report.

## Troubleshooting

**A mode says it is not installed.** That build shipped without the helper it needs. The Windows bundle carries Tor and the WARP sidecar; Linux and macOS use the system `tor`, `warp-cli` and `wg-quick`.

**The IP does not change.** Open **Status**; if the route is up but the exit did not move, that route is blocked for this network. Pick another mode.

**The window looks wrong after a restart.** Resize it once; the layout is rebuilt from the window's own size. The dialog size is independent and stored separately.

**The Linux executable shows "Unpacking failed".** Free some disk space in the data folder above and run it again; a half-unpacked folder is replaced on the next start.

**WARP drops when both apps are open.** The Rune and Electron apps share the WARP tunnel port (40001) and the local gate (18120), so a WARP rotation in one restarts the other's tunnel. Run one app at a time, or put one of them on a mode other than WARP.

**Nothing starts.** Check `%APPDATA%\rune-opencode\cli\` — the sidecar is unpacked there on first run. A stale `opencode-cli.exe` can be deleted; it is re-extracted on the next launch.

## Build

See [Build from source](../build.md).
