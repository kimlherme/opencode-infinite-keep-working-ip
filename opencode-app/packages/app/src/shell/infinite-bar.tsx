import { createSignal, For, onCleanup, onMount, Show } from "solid-js"
import { useDialog } from "@opencode/ui/context/dialog"
import { usePlatform } from "@/runtime/platform/platform"
import { autoRotate as auto, setAutoRotate as setAuto, verboseStatus, recovering, advancedMode, setAdvancedMode } from "@/shell/infinite-state"
import { initLook } from "@/shell/infinite-look"
import { SettingsDialog } from "@/shell/settings-dialog"
import { addHistory } from "@/shell/infinite-history"
import { ConnectionDialog } from "@/shell/connection-dialog"
import { AgentsMdDialog } from "@/shell/agents-md-dialog"
import { fixConnection } from "@/shell/infinite-doctor"

type Mode = "WARP" | "TOR" | "PROXY" | "SOCKS" | "MULLVAD" | "WINDSCRIBE" | "PSIPHON" | "LANTERN" | "URNETWORK" | "NONE"
// Auto is not a mode of its own: the engine tries WARP, Psiphon and Lantern in that order,
// keeps the first that works, and the bar keeps showing Auto while that choice stands.
type Choice = Mode | "AUTO"
type Result = { ok: boolean; message: string; ip?: string }

const modes: { id: Choice; label: string; title: string }[] = [
  { id: "AUTO", label: "Auto", title: "Tries WARP, Psiphon and Lantern in that order and uses the first that works. When a route runs out of clean IPs, moves to the next one." },
  { id: "WARP", label: "WARP", title: "Cloudflare WARP, built into OpenCode. Nothing to install." },
  { id: "TOR", label: "Tor", title: "Tor network. Changes exit node on rotation." },
  { id: "PSIPHON", label: "Psiphon", title: "Psiphon network. Changes exit country on rotation. Ships with the app." },
  { id: "LANTERN", label: "Lantern", title: "Lantern network. Changes server on rotation. Ships with the app." },
  { id: "URNETWORK", label: "URnetwork", title: "URnetwork. Residential exit addresses. Free account created on first use." },
  { id: "PROXY", label: "Proxy", title: "Your proxy list, or the free list when it is empty." },
  { id: "SOCKS", label: "SOCKS5", title: "Your SOCKS5 servers, reached through a local bridge. Needs a list in Settings." },
  { id: "MULLVAD", label: "Mullvad", title: "Mullvad app: switches server. Needs Mullvad installed and logged in." },
  { id: "WINDSCRIBE", label: "Windscribe", title: "Windscribe app: switches server. Needs Windscribe installed and logged in." },
  { id: "NONE", label: "None", title: "Direct connection, no proxy." },
]

// The bar keeps two modes: Auto and None. Advanced (the same switch as Settings, Advanced mode) shows every mode here
// without leaving the chat, the same list Status carries.
const visibleModes = (all: boolean) => (all ? modes : modes.filter((item) => item.id === "AUTO" || item.id === "NONE"))

const button =
  "inline-flex h-7 items-center gap-1.5 px-3 rounded-md text-v2-text-text-base bg-v2-background-bg-layer-02 hover:bg-v2-overlay-simple-overlay-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-v2-border-border-focus disabled:opacity-50 disabled:pointer-events-none"

const names: Record<string, string> = {
  AUTO: "Auto",
  WARP: "WARP",
  TOR: "Tor",
  PROXY: "Proxy",
  SOCKS: "SOCKS5",
  MULLVAD: "Mullvad",
  WINDSCRIBE: "Windscribe",
  PSIPHON: "Psiphon",
  LANTERN: "Lantern",
  URNETWORK: "URnetwork",
  NONE: "None",
}
const modeLabel = (mode: string) => names[mode] ?? mode

// First-run marker: kept in this app's local storage, like the other per-computer preferences.
const SETUP_KEY = "opencode.infinite.setup"
const readFlag = (key: string) => {
  try {
    return localStorage.getItem(key)
  } catch {
    return "1"
  }
}
const writeFlag = (key: string, value: string) => {
  try {
    localStorage.setItem(key, value)
  } catch {
    // Without storage the setup would repeat; readFlag answers "done" then, so it never loops.
  }
}

// Bottom bar with the OpenCode Infinite controls: connection choice, limit reset, IP check, auto-rotate and settings.
export function InfiniteBar() {
  const platform = usePlatform()
  const dialog = useDialog()
  const infinite = platform.infinite
  const [mode, setMode] = createSignal<Mode>("NONE")
  const [selected, setSelected] = createSignal<Choice>("NONE")
  const [busy, setBusy] = createSignal(false)
  // What the bar says while busy: a mode switch connects, only a rotation changes the IP.
  const [busyWord, setBusyWord] = createSignal("Changing IP…")
  const [result, setResult] = createSignal<Result | undefined>()
  // Advanced in the bar: every mode, the same list Status carries. Off by default so the bar stays two buttons wide.
  const allModes = advancedMode
  const toggleAll = () => setAdvancedMode(!allModes())

  // The window can load before the main-process handlers finish wiring on a first launch. A first call that fails for
  // that reason is retried instead of surfacing "Desktop IPC handler failed" over the chat.
  const initial = async <T,>(work: () => Promise<T>, tries = 3): Promise<T | undefined> => {
    try {
      return await work()
    } catch (error) {
      if (tries <= 1) {
        console.warn("[infinite] a startup call did not answer", error)
        return undefined
      }
      await new Promise((resolve) => setTimeout(resolve, 400))
      return initial(work, tries - 1)
    }
  }

  onMount(() => {
    initLook()
    if (!infinite) return
    const refresh = () => {
      void initial(() => Promise.all([infinite.getMode(), infinite.getOptions()])).then((found) => {
        if (!found) return
        setMode(found[0])
        setSelected(found[1].autoRoute ? "AUTO" : found[0])
      })
      void initial(() => infinite.checkIp()).then((checked) => checked && setResult(checked))
    }
    refresh()
    void initial(() => infinite.getOptions()).then((options) => options && setAuto(options.auto))
    window.addEventListener("infinite-connection", refresh)
    // First run: set the connection up on its own and show what was found. Never again after that.
    if (readFlag(SETUP_KEY) !== "1") {
      writeFlag(SETUP_KEY, "1")
      dialog.show(() => <ConnectionDialog autostart />)
    }
    // Keeps the dot honest between clicks, and heals a dead connection: a mode other than Direct whose proxy stopped
    // answering is repaired (at most every two minutes), so the chats keep working without anyone clicking.
    let lastHeal = 0
    const timer = setInterval(() => {
      if (busy()) return
      void initial(() => infinite.checkIp()).then((checked) => {
        if (busy() || !checked) return
        setResult(checked)
        // Auto-rotate owns the chosen mode: the doctor switching to Tor in the middle of a limit recovery is what
        // used to leave WARP "connected" but never answering. Only heal when the user runs without Auto-rotate.
        if (checked.ok || mode() === "NONE" || auto() || recovering() || Date.now() - lastHeal < 120_000) return
        lastHeal = Date.now()
        void run("Connection lost — checking the route…", async () => {
          const at = cuts
          const outcome = await fixConnection(infinite!, (message) => setResult({ ok: true, message }), false, true)
          if (at === cuts) setMode(outcome.mode) // the highlight stays: the repair keeps the named mode, or Auto
          return { ok: outcome.ok, message: outcome.message, ip: outcome.ip }
        }, "Connecting…")
      })
    }, 20_000)
    onCleanup(() => {
      clearInterval(timer)
      window.removeEventListener("infinite-connection", refresh)
    })
  })

  const saveOptions = (next: boolean) => {
    setAuto(next)
    void infinite?.getOptions().then((options) => infinite.setOptions({ ...options, auto: next }))
  }

  // Bumped by None, which cuts in on a running action: that action's late answer must not flip the bar back.
  let cuts = 0

  // Every action is single-flight, and the service restart behind it can take a while.
  const run = async (label: string, work: () => Promise<Result>, word = "Changing IP…") => {
    if (busy()) return
    const at = cuts
    setBusy(true)
    setBusyWord(word)
    setResult({ ok: true, message: label })
    try {
      const done = await work()
      if (at === cuts) setResult(done)
    } catch (error) {
      if (at === cuts) setResult({ ok: false, message: error instanceof Error ? error.message : String(error) })
    } finally {
      if (at === cuts) setBusy(false)
    }
  }

  // Switches the connection and remembers it in the history. The mode only changes when the switch worked.
  const apply = (next: Mode, label: string) =>
    run(`Connecting (${label})…`, async () => {
      const at = cuts
      const applied = await infinite!.setMode(next)
      addHistory({ mode: next, ok: applied.ok, ip: applied.ip })
      if (at !== cuts) return applied
      if (applied.ok) {
        setMode(next)
        return applied
      }
      // The engine may already have saved the new mode: show what it holds now, and Auto if Auto is still on.
      const [now, options] = await Promise.all([infinite!.getMode(), infinite!.getOptions()])
      if (at !== cuts) return applied
      setMode(now)
      setSelected(options.autoRoute ? "AUTO" : now)
      return applied
    }, "Connecting…")

  // Auto: the engine's ordered search, the same one Rune runs.
  const autoConnect = () => {
    setSelected("AUTO")
    return run("Looking for a working route (Auto)…", async () => {
      const at = cuts
      const applied = await infinite!.setMode("AUTO")
      const now = await infinite!.getMode()
      if (at !== cuts) return applied
      setMode(now)
      addHistory({ mode: now, ok: applied.ok, ip: applied.ip })
      return applied
    }, "Connecting…")
  }

  const pick = async (item: { id: Choice; label: string }) => {
    // None always works: it cuts in on the action in flight (the engine supersedes it) instead of waiting.
    if (item.id === "NONE" && busy()) {
      cuts++
      setBusy(false)
    }
    if (busy()) return
    try {
      if (item.id === "AUTO") return await autoConnect()
      setSelected(item.id)
      await apply(item.id as Mode, item.label)
    } catch (error) {
      setResult({ ok: false, message: error instanceof Error ? error.message : String(error) })
    }
  }

  // Under Auto the bar names the route Auto found: "Auto · WARP".
  const shownMode = () => (selected() === "AUTO" ? `Auto · ${modeLabel(mode())}` : modeLabel(mode()))

  return (
    <Show when={infinite}>
      <div
        data-slot="infinite-bar"
        class="shrink-0 flex flex-wrap items-center gap-x-3 gap-y-1.5 px-3 py-1.5 text-12-regular bg-v2-background-bg-deep border-t border-v2-border-border-muted text-v2-text-text-muted"
      >
        <div class="flex flex-wrap items-center gap-1 p-0.5 rounded-lg bg-v2-background-bg-layer-02" role="radiogroup" aria-label="Connection">
          <For each={visibleModes(allModes())}>
            {(item) => (
              <button
                type="button"
                role="radio"
                title={item.title}
                aria-checked={selected() === item.id}
                disabled={busy() && item.id !== "NONE"}
                class="h-6 px-3 rounded-md disabled:pointer-events-none focus-visible:outline focus-visible:outline-2 focus-visible:outline-v2-border-border-focus"
                classList={{
                  "bg-v2-background-bg-accent text-v2-text-text-base": selected() === item.id,
                  "hover:bg-v2-overlay-simple-overlay-hover": selected() !== item.id,
                }}
                onClick={() => void pick(item)}
              >
                {item.label}
              </button>
            )}
          </For>
        </div>

        <button
          type="button"
          class={button}
          title={allModes() ? "Show only Auto and None" : "Show every connection mode here, not only in Status"}
          aria-pressed={allModes()}
          onClick={toggleAll}
        >
          {allModes() ? "Fewer" : "Advanced"}
        </button>
        <button type="button" class={button} title="What works on this computer, and the fix if something does not." onClick={() => void dialog.show(() => <ConnectionDialog />)}>
          Status
        </button>
        <button
          type="button"
          class={button}
          disabled={busy()}
          title="Free limit reached? Same connection, a different IP, checked before it is used. Keeps your chat and your sign-in."
          onClick={() =>
            void run("Getting a new IP…", async () => {
              const changed = await infinite!.newIp()
              // Under Auto the engine may have moved to the next route: the bar reads it again.
              window.dispatchEvent(new Event("infinite-connection"))
              return changed
            })
          }
        >
          Change IP
        </button>
        <button
          type="button"
          class={button}
          role="switch"
          aria-checked={auto()}
          title="Rotates the IP when a limit error shows up or the connection drops. Keeps your session."
          onClick={() => saveOptions(!auto())}
        >
          <span class="size-2 shrink-0 rounded-full" classList={{ "bg-green-500": auto(), "bg-v2-text-text-faint": !auto() }} />
          Auto-rotate
        </button>
        <button
          type="button"
          class={button}
          title="Auto JB: a custom project instruction set every request carries, with bundled and saved presets."
          onClick={() => void dialog.show(() => <AgentsMdDialog />)}
        >
          Auto JB
        </button>
        <button type="button" class={button} title="Connection options, appearance and window size." onClick={() => void dialog.show(() => <SettingsDialog />)}>
          Settings
        </button>

        <span class="ms-auto flex items-center gap-1.5 min-w-0" role="status" aria-live="polite">
          <span
            class="size-2 shrink-0 rounded-full"
            classList={{
              "bg-v2-state-fg-warning animate-pulse": busy(),
              "bg-v2-state-fg-danger": !busy() && result()?.ok === false,
              "bg-green-500": !busy() && result() !== undefined && result()?.ok !== false,
              "bg-v2-text-text-faint": !busy() && result() === undefined,
            }}
          />
          <span class="truncate text-v2-text-text-faint">
            {verboseStatus()
              ? [shownMode(), result()?.ip && `IP ${result()?.ip}`, result()?.message].filter(Boolean).join(" · ")
              : `${shownMode()} · ${busy() ? busyWord() : result() === undefined ? "Checking…" : result()?.ok === false ? "Not connected" : mode() === "NONE" ? "Direct" : "Connected"}`}
          </span>
        </span>
      </div>
    </Show>
  )
}
