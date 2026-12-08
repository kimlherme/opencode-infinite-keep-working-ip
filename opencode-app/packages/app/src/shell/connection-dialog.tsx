import { For, onMount, Show } from "solid-js"
import { createStore } from "solid-js/store"
import { Dialog, DialogBody, DialogHeader, DialogTitleGroup } from "@opencode/ui/dialog"
import { useDialog } from "@opencode/ui/context/dialog"
import { usePlatform } from "@/runtime/platform/platform"
import { addHistory } from "@/shell/infinite-history"
import { diagnose, fixConnection, type Mode, type Row } from "@/shell/infinite-doctor"
import { advancedMode } from "@/shell/infinite-state"
import { SettingsDialog } from "@/shell/settings-dialog"

const chip =
  "px-3.5 py-1.5 rounded-xl text-13-regular transition-colors disabled:opacity-50 bg-v2-background-bg-layer-02 text-v2-text-text-base hover:bg-v2-overlay-simple-overlay-hover"
const primary =
  "px-4 py-2 rounded-xl text-13-regular transition-colors disabled:opacity-50 bg-v2-background-bg-accent text-v2-text-text-base"

/** What the computer has and what works, with one button that fixes the connection. `autostart` runs the fix on open. */
export function ConnectionDialog(props: { autostart?: boolean }) {
  const platform = usePlatform()
  const infinite = platform.infinite
  const dialog = useDialog()
  const [state, setState] = createStore({
    rows: [] as Row[],
    mode: "" as Mode | "",
    busy: false,
    stopping: false,
    message: "",
    ok: true,
  })

  const refresh = async () => {
    if (!infinite) return
    setState({ rows: await diagnose(infinite), mode: (await infinite.getMode()) as Mode })
  }

  const fix = async (fresh: boolean) => {
    if (!infinite || state.busy) return
    setState({ busy: true, ok: true, message: "Starting…" })
    try {
      const outcome = await fixConnection(infinite, (message) => setState({ message }), fresh)
      setState({ ok: outcome.ok, message: [outcome.message, outcome.ip && `IP ${outcome.ip}`].filter(Boolean).join(" · ") })
    } catch (error) {
      setState({ ok: false, message: error instanceof Error ? error.message : String(error) })
    }
    setState({ busy: false })
    window.dispatchEvent(new Event("infinite-connection"))
    await refresh().catch(() => {})
  }

  const stop = async () => {
    if (!infinite || state.stopping) return
    setState({ stopping: true, ok: true, message: "Stopping the current action…" })
    try {
      const stopped = await infinite.stop()
      setState({ ok: stopped.ok, message: stopped.message })
    } catch (error) {
      setState({ ok: false, message: error instanceof Error ? error.message : String(error) })
    }
    setState({ stopping: false })
    window.dispatchEvent(new Event("infinite-connection"))
    await refresh().catch(() => {})
  }

  const use = async (row: Row) => {
    if (!infinite || state.busy) return
    setState({ busy: true, ok: true, message: `Switching to ${row.label}…` })
    try {
      const applied = await infinite.setMode(row.id)
      addHistory({ mode: row.id, ok: applied.ok, ip: applied.ip })
      setState({ ok: applied.ok, message: applied.message })
      window.dispatchEvent(new Event("infinite-connection"))
    } catch (error) {
      setState({ ok: false, message: error instanceof Error ? error.message : String(error) })
    }
    setState({ busy: false })
    await refresh().catch(() => {})
  }

  onMount(() => {
    void refresh()
      .catch(() => {})
      .finally(() => {
        if (props.autostart) void fix(true)
      })
  })

  // Copies what a report needs and nothing private: the mode, how the engine is set, and every
  // route with what it found. Proxy URLs and keys stay out of the text.
  const copyDiagnostics = async () => {
    if (!infinite) return
    const [mode, options, rows] = await Promise.all([infinite.getMode(), infinite.getOptions(), diagnose(infinite)])
    const redact = (text: string) => text.replace(/\/\/[^/@\s]+@/g, "//***@")
    const lines = [
      "OpenCode Infinite diagnostics",
      `when: ${new Date().toISOString()}`,
      `app: ${navigator.userAgent}`,
      `mode: ${mode}`,
      `auto: ${options.auto}  auto-route: ${options.autoRoute ?? false}  fast: ${options.fast}  attempts: ${options.attempts}`,
      `warp engine: ${options.warpEngine}  country: ${options.country || "any"}  used IPs: ${options.burned}`,
      `proxy list: ${options.custom.trim() ? "yours" : "free list"}  socks: ${options.socks.trim() ? "yours" : "none"}  rotate URL: ${options.rotateUrl.trim() ? "set" : "none"}`,
      "",
      "routes:",
      ...rows.map((row) => `- ${row.label}: ${row.state} - ${redact(row.detail)}`),
    ]
    if (state.message) lines.push("", `last: ${redact(state.message)}`)
    // The logs are extra: without them the rest is still worth copying.
    const logs = await Promise.resolve(infinite.diagnosticsLogs?.()).catch(() => "")
    if (logs) lines.push("", redact(logs))
    const text = lines.join("\n")
    try {
      if (platform.writeClipboardText) await platform.writeClipboardText(text)
      else await navigator.clipboard.writeText(text)
      setState({ ok: true, message: "Diagnostics copied." })
    } catch {
      setState({ ok: false, message: "Could not copy the diagnostics." })
    }
  }

  const shown = () => state.rows.filter((row) => advancedMode() || !row.advanced)

  return (
    <Show when={infinite}>
      <Dialog size="wide">
        <DialogHeader>
          <DialogTitleGroup title="Connection" description="What works on this computer. Fix connection tries them in order and leaves the best one in place." />
        </DialogHeader>
        <DialogBody class="min-h-0">
          <div class="flex-1 min-h-0 overflow-y-auto flex flex-col gap-5 px-6 pb-6 pt-2">
            <div class="flex flex-wrap items-center gap-3">
              <button type="button" class={primary} disabled={state.busy || state.stopping} onClick={() => void fix(true)}>
                Fix connection
              </button>
              <button
                type="button"
                class={chip}
                disabled={state.stopping}
                title="Stops the running connection change so another WARP, Tor or proxy can be chosen without waiting for the four-minute lock."
                onClick={() => void stop()}
              >
                {state.stopping ? "Stopping…" : "Stop"}
              </button>
              <button
                type="button"
                class={chip}
                title="Copies the mode, the options and this route list as text, ready to paste in a report."
                onClick={() => void copyDiagnostics()}
              >
                Copy diagnostics
              </button>
              <Show when={state.message}>
                <span
                  class="text-13-regular"
                  classList={{ "text-v2-text-text-muted": state.ok, "text-v2-state-fg-danger": !state.ok }}
                  role="status"
                >
                  {state.message}
                </span>
              </Show>
            </div>
            <div class="flex flex-col gap-2">
              <For each={shown()}>
                {(row) => (
                  <div class="flex items-center gap-3 rounded-xl border border-v2-border-border-muted bg-v2-background-bg-layer-01 px-4 py-3">
                    <div class="flex flex-col gap-0.5 min-w-0 flex-1">
                      <span class="text-13-medium text-v2-text-text-base">
                        {row.label}
                        <Show when={state.mode === row.id}>
                          <span class="ms-2 text-12-regular text-v2-state-fg-success">in use</span>
                        </Show>
                      </span>
                      <span class="text-12-regular text-v2-text-text-faint">{row.detail}</span>
                    </div>
                    <Show when={row.state === "ready" && state.mode !== row.id}>
                      <button type="button" class={chip} disabled={state.busy} onClick={() => void use(row)}>
                        Use
                      </button>
                    </Show>
                    <Show when={row.state === "setup"}>
                      <button type="button" class={chip} onClick={() => dialog.show(() => <SettingsDialog tab="advanced" />)}>
                        Settings
                      </button>
                    </Show>
                  </div>
                )}
              </For>
            </div>
            <Show when={!advancedMode()}>
              <p class="text-12-regular text-v2-text-text-faint">
                More options (your own proxies, SOCKS5, Psiphon, Lantern, URnetwork, Mullvad, Windscribe) show with Settings, Advanced mode.
              </p>
            </Show>
          </div>
        </DialogBody>
      </Dialog>
    </Show>
  )
}
