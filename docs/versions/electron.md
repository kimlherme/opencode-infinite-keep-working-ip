# Electron version

The classic desktop is an Electron app: the OpenCode window is Chromium, wrapped by `packages/desktop`. It ships with its own installer and, on Windows and Linux, with the terminal launchers that do the same job in a console.

- Current desktop: **2.64.0**, published in release **v2.64.0**.
- Windows: `OpenCode-Infinite-Desktop.exe` (293 MB), a one-click installer.
- Linux: `opencode-desktop-linux-x86_64.AppImage`, one file that runs as it is.
- macOS: the last build is 2.2.32 (release v2.60.31); a new one needs a Mac to compile.

Looking for the native shell instead? See [Rune](rune.md).

## Install

### Windows

`OpenCode-Infinite-Desktop.exe` installs the app. It needs no terminal, no Cloudflare WARP app, no WireGuard and no administrator rights. The installer is not Authenticode-signed, so SmartScreen may warn; check the SHA-256 before choosing **More info › Run anyway**.

1. Install and open it.
2. Use the bottom bar: **Auto**, **None**, **Advanced**, **Status**, **Change IP**, **Auto-rotate**, **Settings**.
3. On the first free-tier limit, Infinite changes the IP and continues the chat by itself.

### Linux

```bash
chmod +x opencode-desktop-linux-x86_64.AppImage
./opencode-desktop-linux-x86_64.AppImage
```

The AppImage is x64 only and updates itself from `latest-linux.yml`. They use the system `warp-cli`, `tor` and `wg-quick` when those modes are selected; the built-in WARP tunnel needs no driver. A missing prerequisite is reported, never silently replaced by a route you did not pick.

### macOS

`opencode-desktop-mac-arm64.app.tar` (Apple Silicon) or `opencode-desktop-mac-x64.app.tar` (Intel). Extract with `tar -xf`, move `OpenCode.app` to **Applications**, then open it. macOS 13 or newer.

The bundle is ad-hoc signed, not notarized. On first launch, right-click **Open**, or:

```bash
xattr -dr com.apple.quarantine /Applications/OpenCode.app
```

## What the desktop includes

- **Auto:** Tries WARP, Psiphon and Lantern in that order (the routes whose new IP resets the free limit) and uses the first that connects; Direct when none does. While Auto is picked, a route that runs out of clean IPs hands over to the next one. The bar keeps showing **Auto**.
- **Network modes:** built-in WARP, Psiphon, Lantern, URnetwork, Tor, HTTP proxy, SOCKS5, Mullvad and Windscribe. Only OpenCode uses the selected route; the browser and other apps stay direct.
- **Change IP:** One press, same route, a new exit address. Keeps the chat and the sign-in, tests the new address on a temporary chat, and keeps rotating while the free model still answers "limit". A mode you picked by name stays that mode: when it runs out of clean addresses the message says so and nothing else changes. Only **Auto** moves on to the next route. On **None** there is no IP to change, so it says so (under Auto it searches for a route again).
- **Auto-rotate:** on by default. After a free limit, new IPs are tried on a temporary chat. Default is **15 attempts** (15 to 50 in Settings). The first IP that answers is used, then the waiting chats resume.
- **Stop:** releases the network lock immediately if an attempt hangs.
- **No visible `continue`:** the resume is a hidden message; the temporary probe chat is deleted.
- **Red notice:** “free limit reached / changing IP” appears in the chat and in the bottom bar. The full IP and timings appear only with **Settings › Basic › Full detail**.
- **Providers:** DeepAI and OmniRoute are normal OpenCode providers in **Settings › Providers**.
- **Updates:** the version is in **Settings › About**; the in-app updater installs the next Electron build from this repository (`latest.yml` on Windows, `latest-linux.yml` for the AppImage).
- **Appearance:** themes, background image, text color and voice dictation.

## Auto JB (custom AGENTS.md profile)

**Auto JB** in the bottom bar is a toggle for an extra, separate set of project instructions that
rides ahead of every request, apart from the workspace's own AGENTS.md. No jailbreak text ships
with it — it is the mechanism (a toggle, an editor, presets), and three things can feed it:

- **Default** sends nothing, unless this checkout has `agents/default.md` at the repository root
  — when it does, that file's content is what "Default" sends.
- **Bundled presets** are every other `.md` file under that same repository `agents/` folder,
  shared by both desktops (Rune and Electron read the same files). Add, rename or remove one and
  rebuild to change the list; they cannot be deleted from the dialog.
- **Your own presets** come from two places: type instructions into the dialog and click **Save**,
  or drop a `.md` file into `<data>/agents-md/custom/` on this machine — shown in the dialog,
  never shared, never committed to this repository.

Turning it off clears the file the sidecar reads, so nothing is sent even though the setting stays
configured; turning it back on needs no restart.

## Terminal launchers

`OpenCode Infinite.bat` runs the normal OpenCode on Windows with WARP, Tor, free proxies, SOCKS5, Route64, WireGuard/VPN Gate, IP search, automatic resume and a portable configuration. One file, no installation. `opencode-infinite.sh` is the Linux equivalent. There is no macOS launcher; use the desktop app there.

```powershell
$d = [Environment]::GetFolderPath('Desktop')
iwr 'https://gitlab.com/api/v4/projects/88367491/packages/generic/opencode-infinite/2.60.31/OpenCode-Infinite.bat' -UseBasicParsing -OutFile "$d\OpenCode-Infinite.bat"
& "$d\OpenCode-Infinite.bat"
```

```bash
mkdir -p ~/.local/share/opencode-infinite
curl -fsSL 'https://gitlab.com/api/v4/projects/88367491/packages/generic/opencode-infinite/2.60.31/opencode-infinite.sh' \
  -o ~/.local/share/opencode-infinite/opencode-infinite.sh
bash ~/.local/share/opencode-infinite/opencode-infinite.sh
```

The launcher asks before installing anything.

## Connection modes

| Mode | Desktop | Launcher | Notes |
|---|---|---|---|
| **WARP** | Auto / built-in | Yes | Cloudflare WARP in local proxy mode. A new registration gives a new exit IP. |
| **TOR** | Yes | Yes | Portable Tor on Windows; the system Tor on Linux and macOS. |
| **PROXY** | Yes | Yes | Free HTTP proxies or your own `host:port` list. Dead entries are skipped. |
| **SOCKS5** | Yes | Yes | Your SOCKS5 servers, exposed to OpenCode through a local HTTP bridge. |
| **PSIPHON** | Yes (Windows) | No | Bundled Psiphon core. A rotation is a new core on another region; requests wait at a local gate meanwhile. |
| **LANTERN** | Yes (Windows) | No | Bundled Lantern engine. A rotation is a fresh engine on another server; requests wait at a local gate meanwhile. |
| **URNETWORK** | Yes | No | A hosted proxy whose traffic exits through a member's home connection, so sites see a residential address. The free account is created by the API on first use; a rotation replaces the proxy. |
| **MULLVAD / WINDSCRIBE** | Yes | Yes | Rotates locations through the installed client. |
| **NONE** | Yes | Yes | Direct connection. |
| **VPN GATE** | — | Windows only | Public OpenVPN servers; needs an administrator window. |

## How a limit is recovered

1. OpenCode reports `provider.free-limit`.
2. Infinite takes the network lock and changes the exit.
3. It sends one short message on a temporary chat, through the running service, to prove the new IP can answer.
4. If the probe answers, the temporary chat is deleted and the waiting chats receive a hidden resume message.
5. If the IP is still limited, the next IP is tried.

The temporary chat is the only session Infinite deletes.

## Files and settings

| What | Where |
|---|---|
| Desktop settings and network history | Electron `userData` folder (`infinite.json`) |
| Auto JB toggle, active content, saved presets | `agents-md.json` in that folder |
| Auto JB: your own dropped-in `.md` presets | `agents-md/custom/` in that folder |
| Providers and API keys | OpenCode config directory (`opencode.json`) |
| OpenCode sessions | OpenCode data directory |
| Launcher settings | `%LOCALAPPDATA%\opencode-infinite\` (Windows) or `~/.config/opencode-infinite/` (Linux) |
| Infinite WARP registration | `warp-direct.json` in Infinite's state folder |
| Probe sessions | Created with the title `IP probe`, deleted after the check |

Do not share `opencode.json`, `auth.json` or the WARP registration file: they contain credentials.

## Verify a download

Each release has its own `SHA256SUMS`; the [v2.62.0 file](https://gitlab.com/api/v4/projects/88367491/packages/generic/opencode-infinite/2.62.0/SHA256SUMS) covers every file in that release.

```bash
sha256sum -c SHA256SUMS
```

```powershell
Get-FileHash .\OpenCode-Infinite-Desktop.exe -Algorithm SHA256
```

The `sha512` value inside `latest.yml` is updater metadata, not the public checksum.

## Troubleshooting

**The limit notice stays red and the IP does not change.** Open **Status › Fix connection**. It runs Auto (WARP, Psiphon, Lantern, then Direct) and says which route it found. The repair that runs by itself every few minutes only reconnects the route in use: it never swaps a mode you picked by name.

**Auto-rotate runs but the chat hits the limit again.** That IP was already spent. Infinite remembers used IPs and does not hand the same one back immediately. If the account itself is limited, another IP cannot help.

**WARP does not answer.** The desktop uses its bundled tunnel when the Cloudflare app is missing or stopped. Open **Status** to see whether the selected engine is available.

**WARP drops when both apps are open.** The Rune and Electron apps share the WARP tunnel port (40001) and the local gate (18120), so a WARP rotation in one restarts the other's tunnel. Run one app at a time, or put one of them on a mode other than WARP.

**A provider does not appear.** Use **Settings › Providers**. DeepAI needs a browser sign-in or an API key; OmniRoute needs its server address and key.

**`ECONNREFUSED 127.0.0.1:40000` after updating.** That port is the Cloudflare WARP proxy, not the OpenCode server. Update to desktop 2.2.31 or newer and restart; deleting `service.json`, the database or the chats is not necessary.

## Build

See [Build from source](../build.md).
