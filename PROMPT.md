# Build task — OpenCode Infinite (Rune) desktop, with the "keep working IP" fix

This repository is a snapshot of **OpenCode Infinite (Rune)** with one local patch already
applied. Your job is to produce a working Linux x86_64 `opencode-desktop` binary from it.

## What the patch does (do not revert it)

`opencode-app/crates/infinite-core/src/engine/probe.rs`, function `hunt_chain`:

- An exit IP that is in the 24h `burned` cache, or that equals the IP just left, used to be
  skipped **without probing**. WARP re-hands the same small pool of exits, so an exit that
  had free quota again was silently skipped.
- Now such a candidate is marked `reused` and goes through the normal quick probe
  (`probe_ip_impl`); it is kept when the probe answers `ok`. Only a real `limit` answer skips it.
- A `limit` from a re-tested (burned) address does not count toward the "account spent"
  `limit_streak` and does not trigger the WARP-client fallback.

The full patch is also in `keep-working-ip.patch` at the repo root.

## Environment

- Linux x86_64, **at least 16 GB RAM** and **40 GB free disk**. This is a very large Rust
  workspace (the desktop links the whole Rune UI); 8 GB is not enough for a release link.
- Rust **1.99.1 exactly** (the `rune` dependency requires it):

```bash
rustup toolchain install 1.99.1 --profile minimal
rustup default 1.99.1        # or export RUSTUP_TOOLCHAIN=1.99.1
```

- `bun` is **not** needed: `rune/apps/desktop/build.rs` reads and embeds the JS plugins from
  `rune/plugins` itself.
- If a C dependency fails to build, install: `build-essential pkg-config libssl-dev
  libasound2-dev libxkbcommon-dev libwayland-dev`.

## Critical build gotcha

`opencode-app/.cargo/config.toml` hardcodes a Windows target dir:

```toml
[build]
target-dir = "C:/Temp/oc-rs-t"
```

On Linux that creates a literal `C:` directory in the workspace. **Always override it:**

```bash
export CARGO_TARGET_DIR=$HOME/oc-rs-t
```

## Build

```bash
cd opencode-app

export CARGO_TARGET_DIR=$HOME/oc-rs-t
export RUSTUP_TOOLCHAIN=1.99.1

# Match the installed 2.64.0 build so the app keeps using ~/.local/share/rune-opencode/cli/2.64.0-x64
export OPENCODE_RUNE_BUILD_CHANNEL=latest
export OPENCODE_RUNE_VERSION=2.64.0

cargo build --profile release-quick -p opencode-desktop
```

- Use `release-quick` (thin profile, `lto = false`). `release` / `release-fat` need far more
  RAM and time.
- Use `-j 4` (or `-j 2`) if the machine has 16 GB RAM or less.
- Keep the default features (`knobs`, `office`, `stories`, plus the Linux `browser` engine).
  `--no-default-features --features knobs` also compiles, but drops Office previews and the
  embedded browser.

Expected output: `$HOME/oc-rs-t/release-quick/opencode-desktop` (~100–200 MB).

## Verify before you finish

```bash
# 1. The fix must still be in the source
grep -n "let reused = ip" opencode-app/crates/infinite-core/src/engine/probe.rs

# 2. The engine unit tests must pass (57 tests)
cd opencode-app && CARGO_TARGET_DIR=$HOME/oc-rs-t cargo test -p infinite-core

# 3. The binary exists and runs
"$HOME/oc-rs-t/release-quick/opencode-desktop" --version   # or: file <binary>
sha256sum "$HOME/oc-rs-t/release-quick/opencode-desktop"
```

## Deliverable

Report:

1. whether the build succeeded, with the last 50 lines of cargo output on failure;
2. the binary's path, size and SHA-256;
3. the commit hash / worktree state.

Do **not** commit the binary into the repository (GitHub rejects files over 100 MB). If a
GitHub token with `repo` scope is available in the environment, publish it as a release asset:

```bash
gh release create v2.64.0-keep-ip \
  "$HOME/oc-rs-t/release-quick/opencode-desktop" \
  --title "OpenCode Infinite 2.64.0 + keep-working-ip" \
  --notes "Built from this repo. Replaces opencode-desktop in the portable install."
```

Otherwise leave the binary in the workspace and report its path; the maintainer will collect
it from the build machine / Actions artifact.
