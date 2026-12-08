import type { Platform } from "@/runtime/platform/platform"
import { addHistory } from "@/shell/infinite-history"

// The connection doctor: finds what works on this computer and puts the best option in place, using the same calls the
// bottom bar uses. Everything here is a decision about order; the network work stays in the main process.

type Infinite = NonNullable<Platform["infinite"]>
export type Mode = "WARP" | "TOR" | "PROXY" | "SOCKS" | "MULLVAD" | "WINDSCRIBE" | "PSIPHON" | "LANTERN" | "URNETWORK" | "NONE"
/** ready: can be used now. install: a program is missing and can be installed. setup: needs something from the user. */
export type RowState = "ready" | "install" | "setup"
export type Row = { id: Mode; label: string; state: RowState; detail: string; advanced: boolean }
export type Outcome = { ok: boolean; mode: Mode; ip?: string; message: string }

const LABELS: Record<Mode, string> = {
  WARP: "WARP",
  TOR: "Tor",
  PROXY: "Proxy",
  SOCKS: "SOCKS5",
  MULLVAD: "Mullvad",
  WINDSCRIBE: "Windscribe",
  PSIPHON: "Psiphon",
  LANTERN: "Lantern",
  URNETWORK: "URnetwork",
  NONE: "Direct",
}
export const modeName = (mode: Mode) => LABELS[mode]

/** What each connection needs and whether this computer has it. Makes no change. */
export async function diagnose(infinite: Infinite): Promise<Row[]> {
  const [warp, options, mullvad, windscribe, psiphon, lantern] = await Promise.all([
    infinite.toolPlan("WARP"),
    infinite.getOptions(),
    // The engine's own checks, the ones Rune's Status uses: a route whose program is missing is not ready.
    infinite.toolPlan("MULLVAD"),
    infinite.toolPlan("WINDSCRIBE"),
    infinite.toolPlan("PSIPHON"),
    infinite.toolPlan("LANTERN"),
  ])
  // WARP has two engines. Built in (or Automatic) ships with the app and never needs an installation; only an explicit
  // Cloudflare-app choice can be unavailable, and that is a settings problem, not something to install from here.
  const warpRow: Row =
    options.warpEngine === "client"
      ? warp.installed
        ? { id: "WARP", label: LABELS.WARP, state: "ready", detail: "Cloudflare app selected. Its proxy on port 40000.", advanced: false }
        : {
            id: "WARP",
            label: LABELS.WARP,
            state: "setup",
            detail: "Cloudflare app selected but not installed. Switch to Built into OpenCode in Settings, Advanced.",
            advanced: false,
          }
      : { id: "WARP", label: LABELS.WARP, state: "ready", detail: "Built into OpenCode. Nothing to install.", advanced: false }
  return [
    warpRow,
    { id: "TOR", label: LABELS.TOR, state: "ready", detail: "Included in the app. Slower, a good fallback.", advanced: false },
    psiphon.installed
      ? { id: "PSIPHON", label: LABELS.PSIPHON, state: "ready", detail: "Psiphon app running, or its core found. Changes exit country on rotation.", advanced: false }
      : { id: "PSIPHON", label: LABELS.PSIPHON, state: "install", detail: "Start the Psiphon app, or put psiphon-tunnel-core.exe in %LOCALAPPDATA%\\Programs\\Psiphon3.", advanced: false },
    lantern.installed
      ? { id: "LANTERN", label: LABELS.LANTERN, state: "ready", detail: "Lantern app installed, or its engine found. Changes server on rotation.", advanced: false }
      : { id: "LANTERN", label: LABELS.LANTERN, state: "install", detail: "Install the Lantern app, or put lantern-radiance.exe in %LOCALAPPDATA%\\Programs\\Lantern.", advanced: false },
    { id: "URNETWORK", label: LABELS.URNETWORK, state: "ready", detail: "Free account, created on first use. Residential exit addresses.", advanced: false },
    { id: "NONE", label: LABELS.NONE, state: "ready", detail: "Your own connection, no proxy.", advanced: false },
    options.custom
      ? { id: "PROXY", label: LABELS.PROXY, state: "ready", detail: "Uses your proxy list.", advanced: true }
      : { id: "PROXY", label: LABELS.PROXY, state: "ready", detail: "No list of yours: uses a free list (unreliable).", advanced: true },
    options.socks
      ? { id: "SOCKS", label: LABELS.SOCKS, state: "ready", detail: "Uses your SOCKS5 servers.", advanced: true }
      : { id: "SOCKS", label: LABELS.SOCKS, state: "setup", detail: "Add SOCKS5 servers in Settings, Advanced.", advanced: true },
    mullvad.installed
      ? { id: "MULLVAD", label: LABELS.MULLVAD, state: "ready", detail: "Needs the Mullvad app, logged in.", advanced: true }
      : { id: "MULLVAD", label: LABELS.MULLVAD, state: "install", detail: "Mullvad app not detected.", advanced: true },
    windscribe.installed
      ? { id: "WINDSCRIBE", label: LABELS.WINDSCRIBE, state: "ready", detail: "Needs the Windscribe app, logged in.", advanced: true }
      : { id: "WINDSCRIBE", label: LABELS.WINDSCRIBE, state: "install", detail: "Windscribe app not detected.", advanced: true },
  ]
}

let running: Promise<Outcome> | undefined

/**
 * Puts a working connection in place. Without `fresh` a connection that already answers is left alone.
 * A repair from the dialog runs Auto, the engine's ordered search shared with Rune (WARP, Psiphon, Lantern, then
 * Direct). A background repair (`keepRoute`) only reconnects the route in use: a mode picked by name is never
 * swapped for another one, and under Auto the search itself picks.
 * One run at a time; a second call gets the result of the first.
 */
export function fixConnection(
  infinite: Infinite,
  report: (text: string) => void,
  fresh = false,
  keepRoute = false,
): Promise<Outcome> {
  running ??= attempt(infinite, report, fresh, keepRoute).finally(() => {
    running = undefined
  })
  return running
}

async function attempt(
  infinite: Infinite,
  report: (text: string) => void,
  fresh: boolean,
  keepRoute: boolean,
): Promise<Outcome> {
  const current = (await infinite.getMode()) as Mode
  if (!fresh) {
    report("Checking the connection…")
    const checked = await infinite.checkIp()
    if (checked.ok && checked.ip) return { ok: true, mode: current, ip: checked.ip, message: `${modeName(current)} works` }
  }
  const auto = !keepRoute || (await infinite.getOptions()).autoRoute === true
  report(auto ? "Auto: looking for a route that works…" : `Reconnecting ${modeName(current)}…`)
  const applied = await infinite.setMode(auto ? "AUTO" : current)
  const mode = auto ? ((await infinite.getMode()) as Mode) : current
  addHistory({ mode, ok: applied.ok, ip: applied.ip })
  if (busy(applied.message)) return { ok: false, mode: current, message: busyText(applied.message) }
  return { ok: applied.ok, mode, ip: applied.ip, message: applied.ok ? `${modeName(mode)} works` : plain(applied.message) }
}

/** The shell runs one network action at a time; the answer names what holds it. */
const busy = (message: string) => /another action is still running/i.test(message)

function busyText(message: string) {
  const holder = /another action is still running:\s*([^.]*)/i.exec(message)?.[1]?.trim()
  return holder
    ? `Something is already running (${holder}). Wait a few seconds and press Fix connection again.`
    : "Something is already running. Wait a few seconds and press Fix connection again."
}

/** Turns the shell's wording into a sentence a person can act on. */
function plain(message: string) {
  const text = message.trim().replace(/\.$/, "")
  if (!text) return "no answer"
  if (/warp is not available|warp-cli not found/i.test(text))
    return "WARP is unavailable: the Cloudflare app is not installed and the built-in tunnel is missing"
  if (/does not answer|not answering/i.test(text)) return "it started but nothing came back"
  if (/could not create a warp registration/i.test(text)) return "Cloudflare refused a new registration for now"
  if (/tor/i.test(text) && /not|fail|missing/i.test(text)) return "Tor could not start"
  if (/proxy/i.test(text) && /empty|list/i.test(text)) return "no proxy is configured"
  return text.charAt(0).toLowerCase() + text.slice(1)
}
