# Build from source

Both desktop versions live in `opencode-app` and share the engine (`crates/infinite-core`) and the web UI (`packages/app`). Requirements:

- [Bun](https://bun.sh) 1.4 or newer.
- Rust stable with the MSVC target on Windows (or the system toolchain on Linux and macOS).
- Node.js 22 or newer for Linux and macOS packaging.
- The Windows SDK is optional and only needed for signed builds.

```bash
git clone https://gitlab.com/jekooo/opencode-infinite.git
cd opencode-infinite/opencode-app
bun install
```

## Web UI (both versions)

```bash
cd packages/app && bun run build
```

The CLI embeds `packages/app/dist`, so a UI change needs this build before either desktop picks it up.

## Rune desktop

`build-rune.ts` stages a CLI that is already built and the Tor and WARP helpers from `packages/desktop/resources` (`tor/Tor/tor.exe` and `bin/wireproxy.exe` on Windows, `bin/wireproxy-linux-x64` on Linux; they are not in git). Psiphon and Lantern are not shipped: the engine runs a `psiphon-tunnel-core.exe` / `lantern-radiance.exe` the user installs (`OPENCODE_PSIPHON_CORE` / `OPENCODE_LANTERN_CORE`, `PATH`, or `%LOCALAPPDATA%\Programs\Psiphon3` / `%LOCALAPPDATA%\Programs\Lantern`). URnetwork needs no staged helper: it is a hosted proxy, and the API creates the free account on first use. Build the web UI and the CLI first:

```bash
export OPENCODE_CHANNEL=latest OPENCODE_VERSION=2.62.2
(cd packages/app && bun run build)
(cd packages/cli && bun run build --single --baseline)   # Linux: --single is enough for Rune
bun script/build-rune.ts --profile release-thin --out dist/rune
```

That builds the native shell and leaves a runnable bundle in `dist/rune`. `--fast` forces a local build (`local` / `0.0.1`), which is what you want while iterating, as long as you are not testing the updater. On Linux (or WSL) set `CARGO_TARGET_DIR` to a Linux path: `.cargo/config.toml` points the target directory at a Windows path.

For a release, pack the bundle for the updater:

```powershell
tar.exe -a -c -f dist\release-2.62.2\publish\opencode-rune-win-x64.zip -C dist\rune *
```

On Windows, wrap the same zip into the setup (per-user install with Start menu and desktop shortcuts, an Apps & features entry, and in-app updates). Windows PowerShell 5.1 runs the script; the version and channel must match the bundle's:

```powershell
$env:OPENCODE_RUNE_VERSION = "2.62.2"; $env:OPENCODE_RUNE_BUILD_CHANNEL = "latest"; $env:CARGO_TARGET_DIR = "C:\Temp\oc-rs-t"
powershell -File rune\apps\installer\scripts\package.ps1 -Out dist\release-2.62.2\setup -Payload dist\release-2.62.2\publish\opencode-rune-win-x64.zip
Copy-Item dist\release-2.62.2\setup\OpenCode-Rune-2.62.2-windows-x64-setup.exe dist\release-2.62.2\publish\OpenCode-Infinite-Rune-Setup.exe
```

```bash
tar -czf dist/release-2.62.2/publish/opencode-rune-linux-x64.tar.gz -C dist/rune .
bun script/build-rune-portable.ts --version 2.62.2 --payload dist/release-2.62.2/publish/opencode-rune-linux-x64.tar.gz --out dist/release-2.62.2/publish/opencode-rune-linux-x64
```

The staging step skips a CLI that is already in place. To make sure a rebuild carries a fresh sidecar, delete the staged copy first:

```powershell
Remove-Item opencode-app\dist\windows-x64\opencode-cli.exe, opencode-app\dist\windows-x64\opencode-cli.exe.version -ErrorAction SilentlyContinue
```

## Electron desktop

The Electron app has its own version (see [Releases](releases.md)); `OPENCODE_VERSION` must be that one. It bundles the baseline CLI from `packages/cli/dist` (build it first, as above), and `bun run build` also compiles the Infinite napi addons into `resources/native` (`script/build-native.ts`), so it builds only for the machine it runs on.

```powershell
cd packages/desktop
$env:OPENCODE_CHANNEL = "prod"; $env:OPENCODE_VERSION = "2.2.35"
bun run build
bun run pack                                   # the unpacked app in dist/desktop/app
Copy-Item -Recurse ..\..\dist\desktop\app ..\..\dist\electron-win-app
$env:OPENCODE_DESKTOP_APP = "..\..\dist\electron-win-app"
bun run pack                                   # the installer and latest.yml in packages/desktop/dist
```

On Linux, the AppImage alone (rpm needs `rpmbuild`):

```bash
OPENCODE_CHANNEL=prod OPENCODE_VERSION=2.2.35 bun run build
bunx electron-builder --linux --x64 --publish never --config electron-builder.config.ts -c.linux.target=AppImage
```

macOS packages can only be built on a Mac: electron-builder refuses to package for macOS elsewhere, and the napi addons have to be compiled for macOS. Bundles are ad-hoc signed; notarization needs an Apple Developer account.

## Tests

```bash
cd packages/app
bun run test:unit          # 2609 unit tests, the supported command for this package
```

```bash
cd opencode-app
bun run typecheck          # turbo runs the per-package typechecks
cargo test -p opencode-feature-infinite
```

`bun test` on its own is not the right entry point for `packages/app`: the package's runner sets up the DOM and module aliases the suite expects. Use `bun run test:unit`.

## Engine probes

The recovery engine has runnable probes that use the real tunnels:

```bash
cd opencode-app
cargo run -p infinite-core --example switches   # mode switching timings and ports
cargo run -p infinite-core --example limits     # does a new IP reset the free limit? (LIMIT_MODES, LIMIT_EVERY)
cargo run -p infinite-core --example settings   # settings round-trip audit
```

`settings` is the useful one after touching the settings screen: it writes every field, reads it back, and checks the normalized values the engine will really use. It ends by returning the profile to `NONE`, so it leaves the machine direct.
