#!/usr/bin/env bash
# Replace the installed Rune desktop with a build that keeps working exit IPs.
# Usage: ./install-opencode-desktop.sh [new-binary] [app-dir]
set -euo pipefail

NEW="${1:-$HOME/.cache/oc-rs-t/release-quick/opencode-desktop}"
APP_DIR="${2:-$HOME/.local/share/rune-opencode-portable/2.64.0}"
TARGET="$APP_DIR/opencode-desktop"

[ -f "$NEW" ] || { echo "built binary not found: $NEW" >&2; exit 1; }
[ -f "$TARGET" ] || { echo "installed app not found: $TARGET" >&2; exit 1; }

if pgrep -f "opencode-desktop" >/dev/null 2>&1; then
  printf 'OpenCode Infinite is running. Quit it completely, then press Enter to install... '
  read -r _
fi

ts="$(date +%Y%m%d-%H%M%S)"
cp -a "$TARGET" "$TARGET.bak-$ts"
install -m 0755 "$NEW" "$TARGET"
echo "installed: $TARGET"
echo "backup:    $TARGET.bak-$ts"
echo "Start OpenCode Infinite again to use it."
