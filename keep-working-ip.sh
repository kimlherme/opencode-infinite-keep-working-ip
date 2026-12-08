#!/usr/bin/env bash
# Keep OpenCode Infinite (Rune) re-testing every exit IP instead of silently skipping the
# ones it has marked "burned".
#
# Why: the engine keeps up to 200 used IPs in infinite.json ("burned") for 24h and skips a
# candidate that is in that list *without probing it*. WARP often hands the same small pool
# of exits back, so an exit that actually has free usage can be skipped. Emptying the list
# makes the engine probe every candidate again and keep the one that answers.
#
# This is the no-rebuild fallback. The permanent fix is the Rust patch in
# keep-working-ip.patch (rebuilt opencode-desktop). Run this while the app is open; it only
# rewrites the two burned fields and leaves every other setting untouched.
#
# Usage:  ./keep-working-ip.sh            (watch the default data dir)
#         ./keep-working-ip.sh /path/infinite.json
#         ./keep-working-ip.sh --once     (clear once and exit)
set -u

FILE="${1:-${XDG_DATA_HOME:-$HOME/.local/share}/rune-opencode/infinite.json}"
LOG="${XDG_STATE_HOME:-$HOME/.local/state}/opencode-infinite/keep-working-ip.log"
ONCE=0
[ "${1:-}" = "--once" ] && { ONCE=1; FILE="${2:-${XDG_DATA_HOME:-$HOME/.local/share}/rune-opencode/infinite.json}"; }
mkdir -p "$(dirname "$LOG")" 2>/dev/null || true

log() { printf '%s %s\n' "$(date '+%F %T')" "$*" >>"$LOG"; }

clear_once() {
  python3 - "$FILE" <<'PY'
import json, os, sys, time
path = sys.argv[1]
try:
    st1 = os.stat(path)
    with open(path, encoding="utf-8") as f:
        data = json.load(f)
except FileNotFoundError:
    sys.exit(10)
except Exception as e:
    print(f"read: {e}", file=sys.stderr)
    sys.exit(11)

burned = data.get("burned") or []
burned_at = data.get("burnedAt") or 0
if not burned and not burned_at:
    sys.exit(0)  # nothing to do

data["burned"] = []
data["burnedAt"] = 0
tmp = f"{path}.keep.{os.getpid()}.tmp"
try:
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f, ensure_ascii=False, separators=(",", ":"))
        f.flush()
        os.fsync(f.fileno())
    # Do not clobber a write the app made after our read (its writes move mtime).
    st2 = os.stat(path)
    if (st2.st_mtime_ns, st2.st_size) != (st1.st_mtime_ns, st1.st_size):
        os.unlink(tmp)
        sys.exit(2)  # race: try again on the next tick
    os.replace(tmp, path)
except Exception as e:
    try:
        os.unlink(tmp)
    except OSError:
        pass
    print(f"write: {e}", file=sys.stderr)
    sys.exit(11)
print(f"cleared {len(burned)} burned IP(s)")
PY
}

if [ "$ONCE" = 1 ]; then
  clear_once; rc=$?
  [ "$rc" = 0 ] && log "cleared once: $FILE"
  exit 0
fi

log "watching $FILE"
trap 'log "stopped"; exit 0' INT TERM
while :; do
  out=$(clear_once 2>&1); rc=$?
  [ -n "$out" ] && log "$out"
  [ "$rc" = 10 ] && log "waiting for $FILE"
  sleep 1
done
