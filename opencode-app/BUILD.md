# OpenCode Infinite (desktop app): build it yourself

This folder is the whole source of the desktop app. Clone the repository and build; nothing else has to be downloaded by hand except the Tor bundle (step 3).

You need Windows 10 / 11 (x64), [Git](https://git-scm.com) and [Bun](https://bun.sh) (the version in `packageManager` of `package.json`, or a compatible one).

## 1. Install

```powershell
git clone https://gitlab.com/jekooo/opencode-infinite.git
cd opencode-infinite\opencode-app
bun install
```

## 2. Build the CLI

The app bundles its own CLI. It must be built from this source: the published or "dev" CLI does not have the Infinite changes (for example the DeepAI provider).

```powershell
cd packages\cli
$env:OPENCODE_CHANNEL = "infinite-desktop-2.2.8"
bun run build --single --baseline
```

The result is `packages\cli\dist\cli-windows-x64-baseline\`. Keep the channel name: the desktop app finds the background service by it (`service-infinite-desktop-2.2.8.json`) and the CLI version becomes `0.0.0-infinite-desktop-2.2.8-<timestamp>`.

## 2b. Build the Rune desktop app

The Rune build is the one that ships: the native Rust shell in `rune\`. It bundles the CLI from
step 2 beside itself and starts it as the background service.

```powershell
cd ..
$env:OPENCODE_CHANNEL = "latest"     # `local`/unset builds are development builds
$env:OPENCODE_VERSION = "2.62.2"     # required for the `latest` channel
bun script\build-rune.ts --profile release-thin --out dist\rune-opt
```

Profiles, from fastest to what the release workflow uses:

| `--profile` | LTO | Use |
| --- | --- | --- |
| `dev-fast` (`--fast`) | no | edit-run loop |
| `release-quick` (default) | no | iterate on a release build in minutes |
| `release-thin` | thin | near-`release` speed at a fraction of the memory |
| `release` (`--release`) | fat | what ships: 25 to 60 minutes and about 10 GB for one rustc |

The output directory gets the app plus `opencode-cli.exe` and `opencode-cli.version`: the app
stages the service under that version (`cli/2.62.2-x64`), and reads the file instead of spawning
the 250 MB binary at startup. The build fails when no CLI was built, rather than shipping a package
that falls back to whatever `opencode` is on `PATH`.

Rune also stages the two binaries its network modes run from beside the app: the portable Tor from
step 3, the WARP tunnel (`packages\desktop\resources\bin\wireproxy.exe`, a static Go binary).
Psiphon and Lantern are not shipped. The engine runs a `psiphon-tunnel-core.exe` / `lantern-radiance.exe` the
user installs: `OPENCODE_PSIPHON_CORE` / `OPENCODE_LANTERN_CORE`, `%LOCALAPPDATA%\Programs\Psiphon3` /
`%LOCALAPPDATA%\Programs\Lantern`, `PATH`, or `resources\bin` in a local build.
They land in `resources\tor` and `resources\bin` next to the executable, which is where the engine
looks. URnetwork needs no binary: it is a hosted proxy, and its free account is created by the API on
first use. A release build fails when the helper binaries are missing, because a package without them
still renders the Tor and WARP buttons and every connect then fails with "missing from this build";
`--fast` only warns.

`build-rune.ts` takes the channel and version from `OPENCODE_CHANNEL` / `OPENCODE_VERSION`
(as every other build in this repo does) and bakes them into the binary: the window title, the
single-instance name, the updater channel and the service version all come from them. A build
without a channel is a `local` build: no updater, no install integration, and a sidecar staged as
`0.0.0-…`.

## 3. Add the Tor bundle

The installer carries a portable Tor. Download the Tor Expert Bundle for Windows (x86_64) from <https://www.torproject.org/download/tor/> and copy it into `packages\desktop\resources\tor\`:

```
packages\desktop\resources\tor\
  Tor\tor.exe
  Tor\pluggable_transports\lyrebird.exe
  Tor\pluggable_transports\conjure-client.exe
  data\geoip
  data\geoip6
```

This folder is ignored by git. To build without Tor, remove the `resources/tor` lines from `packages/desktop/electron-builder.config.ts` and from `electron-builder.config.test.ts`.

## 4. Build and pack the app

```powershell
cd ..\desktop
$env:OPENCODE_CHANNEL = "prod"
bun run build
bun run pack
```

`prod` takes the CLI from step 2. Without `OPENCODE_CHANNEL=prod` the build downloads the dev CLI instead, and the Infinite providers are missing.

The packed app is in `dist\desktop\app\` (run `OpenCode.exe` there to try it).

## 5. Build the installer

`pack` empties `dist\desktop`, so copy the app out first:

```powershell
Copy-Item ..\..\dist\desktop\app $env:TEMP\opencode-app -Recurse
$env:OPENCODE_DESKTOP_APP = "$env:TEMP\opencode-app"
bun run pack
```

The installer is `dist\desktop\opencode-desktop-win-x64.exe`. Release it as `OpenCode-Infinite-Desktop.exe`.

## Notes

- WARP mode needs [Cloudflare WARP](https://one.one.one.one) installed; Tor, Proxy, URnetwork and None need nothing else.
- Close OpenCode before you install over it.
- `bun run typecheck` and `bun test` run from `packages/desktop` and `packages/app`, never from the repository root.
