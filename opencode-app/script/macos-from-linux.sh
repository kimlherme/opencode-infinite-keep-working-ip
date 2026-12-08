#!/usr/bin/env bash
# Builds the macOS desktop app from a Linux host. WSL2 counts: it is a real Linux filesystem and a real
# ELF host, which is all electron-builder needs off macOS (it refuses Windows only).
#
# Run it from the Linux filesystem. On /mnt/* (the Windows drive) the extracted .app loses the framework
# symlinks and the executable bits, and the bundle will not launch.
#
#   ./script/macos-from-linux.sh arm64     # what nearly every Mac needs
#   ./script/macos-from-linux.sh x64
set -euo pipefail

arch="${1:-arm64}"

case "$arch" in
  arm64) cli_target="darwin-arm64" ;;
  # The desktop looks for the package @opencode/cli-darwin-x64-baseline, so the CLI build targets the
  # baseline variant while the desktop keeps OPENCODE_TARGET=darwin-x64.
  x64) cli_target="darwin-x64-baseline" ;;
  *)
    echo "usage: $0 [arm64|x64]" >&2
    exit 2
    ;;
esac

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if [[ "$root" == /mnt/* ]]; then
  echo "move the repository onto the Linux filesystem first: /mnt/* drops symlinks and exec bits" >&2
  exit 2
fi

if ! command -v bun >/dev/null 2>&1; then
  echo "bun is not on PATH: curl -fsSL https://bun.sh/install | bash" >&2
  exit 2
fi

# The channel names the background service (service-<channel>.json) and must match the desktop build.
export OPENCODE_CHANNEL="${OPENCODE_CHANNEL:-infinite-desktop-2.2.8}"

# WARP needs the matching Mach-O wireproxy. It is gitignored, so a fresh checkout would otherwise
# produce a mac app whose WARP mode reports the bundled tunnel as missing.
wireproxy_asset="wireproxy_darwin_$([[ "$arch" == "arm64" ]] && echo arm64 || echo amd64).tar.gz"
wireproxy_path="$root/packages/desktop/resources/bin/wireproxy-darwin-$arch"
if [[ ! -x "$wireproxy_path" ]]; then
  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT
  curl -fsSL -o "$tmp/$wireproxy_asset"     "https://github.com/windtf/wireproxy/releases/download/v1.1.3/$wireproxy_asset"
  tar -xzf "$tmp/$wireproxy_asset" -C "$tmp"
  mkdir -p "$(dirname "$wireproxy_path")"
  install -m 0755 "$tmp/wireproxy" "$wireproxy_path"
fi

echo "== install (all platforms: the mac node-pty prebuilds come from here)"
cd "$root"
bun install --os='*' --cpu='*'

echo "== cli: $cli_target"
cd "$root/packages/cli"
OPENCODE_TARGET="$cli_target" bun run build

echo "== desktop: darwin-$arch"
cd "$root/packages/desktop"
OPENCODE_CHANNEL=prod OPENCODE_TARGET="darwin-$arch" NODE_OPTIONS=--max-old-space-size=4096 bun run build

echo "== pack"
OPENCODE_CHANNEL=prod OPENCODE_TARGET="darwin-$arch" bun run pack

bundle="$root/dist/desktop/opencode-desktop-mac-$arch.app.tar"

if [[ ! -s "$bundle" ]]; then
  echo "pack produced no bundle at $bundle" >&2
  exit 1
fi

echo "== $bundle"
echo "on the Mac: tar -xf it, then codesign --force --deep --sign - OpenCode.app"
echo "or, on Linux with apple-codesign: rcodesign sign OpenCode.app"
