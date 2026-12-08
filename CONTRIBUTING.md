# Contributing to OpenCode Infinite

This is a fork: `opencode-app/` vendors the official [OpenCode](https://github.com/anomalyco/opencode)
and `opencode-app/rune/` vendors [OpenCode (Rune)](https://github.com/anomalyco/opencode-rune), both
with this project's own changes on top (the `infinite-core` recovery engine, the WARP/Tor/SOCKS5/
VPN modes, Auto, and the Rune/Electron branding). See [VENDOR.md](VENDOR.md) for where
each vendored tree came from and how to re-sync it.

Two files inside `opencode-app/` are the *upstream* projects' own contributing and release docs
(`opencode-app/CONTRIBUTING.md`, `opencode-app/rune/docs/releasing.md`). They describe GitHub issues,
upstream's CI workflows and upstream's release channels — none of that applies here. This file is the
one to read for this fork.

## Building

See [docs/build.md](docs/build.md) for requirements and the exact commands for both desktop versions.
The short version:

```sh
cd opencode-app
bun install
cd packages/app && bun run build   # both desktops embed this
```

On Windows, the default Rust toolchain here is `stable-x86_64-pc-windows-gnu`, and it fails to build
(the `ring` crate needs `gcc`, which isn't installed). This repo pins
`stable-x86_64-pc-windows-msvc` for `opencode-app/` via a `rustup` directory override, so plain
`cargo check` / `cargo test` already use the right one — no need to type `cargo
+stable-x86_64-pc-windows-msvc` here. If a fresh checkout doesn't have that override, set it once:

```sh
rustup toolchain install stable-x86_64-pc-windows-msvc
rustup override set stable-x86_64-pc-windows-msvc   # run inside opencode-app/
```

## Verification

Before opening a merge request:

```sh
cd opencode-app
cargo check -p infinite-core -p opencode-feature-infinite --all-targets
cargo test -p infinite-core
cd packages/app && bun run test:unit
cd packages/desktop && bun run typecheck
```

`rune/` itself ships with no automated tests, by its own upstream convention (see
`opencode-app/rune/AGENTS.md`) — verify changes there by building and running the app.

## Auto JB bundled presets

The `agents/` folder at the repository root holds `.md` files for the **Auto JB** custom
AGENTS.md-profile feature (see `docs/versions/rune.md` / `docs/versions/electron.md`), shared by
both desktops. `agents/default.md`, if present, is what "Default" sends; every other `.md` file
there becomes a read-only bundled preset. Never put real jailbreak-style instructions here — see
the next section.

## Commits and merge requests

- Conventional commit messages and MR titles: `type(scope): summary` (`feat`, `fix`, `docs`, `chore`,
  `refactor`, `test`). Example: `fix(infinite): restore the chosen route when WARP fails`.
- No AI attribution lines (`Co-Authored-By`, "Generated with", session links) in commits or MR
  descriptions. Use the git identity already configured for this repo.
- Base merge requests on `main`. Keep them focused; explain what you tested.
- Never add anything that removes or weakens a model's safety behavior (jailbreak prompts, "no
  refusal" instruction sets, and the like). A merge request that did this was rejected outright — see
  the closed !11 on this project for why.

## Releasing (Rune)

The release line that matters here is the Rune desktop; see
[docs/releases.md](docs/releases.md) for what the two update manifests are and why some files stay at
the repository root. The procedure to cut one:

1. Decide the next version (`X.Y.Z`). The Rune desktop version and the release tag share it.
2. Bump it everywhere it's written: `README.md`, `docs/versions/rune.md`, and the `OPENCODE_VERSION`
   used when building (see `docs/build.md`).
3. Build the Windows archive and portable exe, and the Linux archive (the Linux build needs to run on
   Linux):
   ```sh
   cd opencode-app
   OPENCODE_CHANNEL=latest OPENCODE_VERSION=X.Y.Z bun script/build-rune.ts --profile release-thin --out dist/rune
   ```
4. Upload the built artifacts (`opencode-rune-win-x64.zip`, `opencode-rune-linux-x64.tar.gz`,
   `opencode-cli-win-x64.exe`) to the GitLab generic package registry at
   `opencode-infinite/X.Y.Z/<artifact>`.
5. Generate the manifests from the staged files — never hand-edit them:
   ```sh
   bun script/publish-rune-manifest.ts --version X.Y.Z --dir <staging-dir>
   ```
   This writes `latest-rune.yml` and `release/opencode/desktop-rune/latest.json`.
6. Update `SHA256SUMS` for the new artifacts.
7. Merge the release branch into `main`, tag `vX.Y.Z` on the merge commit, and create the GitLab
   release pointing at the uploaded artifacts.

## Issues

There's no issue template system here; open an issue describing the problem and, for a bug, how to
reproduce it.
