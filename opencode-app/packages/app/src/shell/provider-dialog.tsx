import { createSignal, onMount, Show } from "solid-js"
import { Dialog, DialogBody, DialogHeader, DialogTitleGroup } from "@opencode/ui/dialog"
import { usePlatform } from "@/runtime/platform/platform"

const field =
  "w-full px-3.5 py-2.5 rounded-xl text-13-regular bg-v2-background-bg-layer-02 text-v2-text-text-base border border-v2-border-border-muted focus:outline-none focus:border-v2-background-bg-accent"
const button =
  "px-4 py-2 rounded-xl text-13-regular transition-colors disabled:opacity-50 bg-v2-background-bg-accent text-v2-text-text-base"
const secondary =
  "px-4 py-2 rounded-xl text-13-regular transition-colors disabled:opacity-50 border border-v2-border-border-muted text-v2-text-text-base hover:bg-v2-background-bg-layer-02"

type Status = {
  deepai: boolean
  deepaiKey: boolean
  omniroute: boolean
  omnirouteKey: boolean
  omnirouteUrl: string
}

/**
 * DeepAI signs in through its own browser OAuth flow (loopback callback); OmniRoute takes any local or remote
 * OpenAI-compatible URL plus its API key. This window stores the result in the normal opencode.json, so the official
 * CLI can show and use both providers without editing files by hand.
 */
export function ProviderDialog() {
  const infinite = usePlatform().infinite
  const [deepaiKey, setDeepaiKey] = createSignal("")
  const [manualKey, setManualKey] = createSignal(false)
  const [omnirouteUrl, setOmnirouteUrl] = createSignal("")
  const [omnirouteKey, setOmnirouteKey] = createSignal("")
  const [state, setState] = createSignal<Status>({
    deepai: false,
    deepaiKey: false,
    omniroute: false,
    omnirouteKey: false,
    omnirouteUrl: "",
  })
  const [busy, setBusy] = createSignal(false)
  const [deepaiBusy, setDeepaiBusy] = createSignal(false)
  const [note, setNote] = createSignal<{ ok: boolean; text: string }>()

  const refresh = async () => {
    if (!infinite) return
    const status = await infinite.providersStatus()
    if (!status) return
    setState(status)
    if (status.omnirouteUrl) setOmnirouteUrl(status.omnirouteUrl)
  }

  onMount(() => {
    void refresh()
  })

  const loginDeepAI = async () => {
    if (!infinite || busy() || deepaiBusy()) return
    setDeepaiBusy(true)
    setNote({ ok: true, text: "Opening the DeepAI sign-in page in your browser…" })
    try {
      const result = await infinite.providersDeepAILogin()
      setNote({ ok: result.ok, text: result.message })
      if (result.ok) {
        setDeepaiKey("")
        setManualKey(false)
        await refresh()
        window.dispatchEvent(new Event("infinite-connection"))
      }
    } catch (error) {
      setNote({ ok: false, text: error instanceof Error ? error.message : String(error) })
    }
    setDeepaiBusy(false)
  }

  const save = async () => {
    if (!infinite || busy() || deepaiBusy()) return
    setBusy(true)
    setNote({ ok: true, text: "Saving and reading the OmniRoute model list…" })
    try {
      const saved = await infinite.providersSave({
        deepaiKey: deepaiKey(),
        omnirouteUrl: omnirouteUrl(),
        omnirouteKey: omnirouteKey(),
      })
      setNote({ ok: saved.ok, text: saved.message })
      if (saved.ok) {
        setDeepaiKey("")
        setOmnirouteKey("")
        await refresh()
        window.dispatchEvent(new Event("infinite-connection"))
      }
    } catch (error) {
      setNote({ ok: false, text: error instanceof Error ? error.message : String(error) })
    }
    setBusy(false)
  }

  const deepaiLabel = () =>
    !state().deepai ? "not listed" : state().deepaiKey ? "connected" : "listed — sign in"

  return (
    <Show when={infinite}>
      <Dialog size="wide">
        <DialogHeader>
          <DialogTitleGroup
            title="Providers"
            description="DeepAI signs in with your DeepAI account. OmniRoute accepts a local or remote OpenAI-compatible URL and its API key. Both stay on this computer."
          />
        </DialogHeader>
        <DialogBody class="min-h-0">
          <div class="flex-1 min-h-0 overflow-y-auto flex flex-col gap-5 px-6 pb-6 pt-2">
            <section class="flex flex-col gap-3 rounded-2xl border border-v2-border-border-muted bg-v2-background-bg-layer-01 p-5">
              <div class="flex flex-col gap-1">
                <h3 class="text-13-medium text-v2-text-text-base">
                  DeepAI
                  <span class="ms-2 text-12-regular text-v2-text-text-faint">{deepaiLabel()}</span>
                </h3>
                <p class="text-12-regular text-v2-text-text-faint">
                  Sign in with your DeepAI account. The browser opens DeepAI, you approve access, and this window
                  saves the resulting account key automatically. No API key is needed.
                </p>
              </div>
              <div class="flex flex-wrap items-center gap-3">
                <button type="button" class={button} disabled={busy() || deepaiBusy()} onClick={() => void loginDeepAI()}>
                  {deepaiBusy() ? "Waiting for DeepAI…" : state().deepaiKey ? "Sign in again" : "Login with DeepAI"}
                </button>
                <button type="button" class={secondary} disabled={busy() || deepaiBusy()} onClick={() => setManualKey((value) => !value)}>
                  {manualKey() ? "Hide API key" : "Use an API key instead"}
                </button>
              </div>
              <Show when={manualKey()}>
                <input
                  class={field}
                  type="password"
                  autocomplete="off"
                  placeholder={state().deepaiKey ? "Leave empty to keep the saved key" : "DeepAI API key"}
                  value={deepaiKey()}
                  onInput={(event) => setDeepaiKey(event.currentTarget.value)}
                />
              </Show>
            </section>

            <section class="flex flex-col gap-3 rounded-2xl border border-v2-border-border-muted bg-v2-background-bg-layer-01 p-5">
              <div class="flex flex-col gap-1">
                <h3 class="text-13-medium text-v2-text-text-base">
                  OmniRoute
                  <span class="ms-2 text-12-regular text-v2-text-text-faint">{state().omniroute ? (state().omnirouteKey ? "configured" : "listed — add a key") : "not listed"}</span>
                </h3>
                <p class="text-12-regular text-v2-text-text-faint">
                  Put any OpenAI-compatible address: a local OmniRoute such as
                  <code class="mx-1 text-v2-text-text-muted">http://127.0.0.1:20128/v1</code>
                  or a server. When you save, the app asks that address for its real model list and stores it.
                </p>
              </div>
              <input
                class={field}
                type="url"
                placeholder="http://127.0.0.1:20128/v1"
                value={omnirouteUrl()}
                onInput={(event) => setOmnirouteUrl(event.currentTarget.value)}
              />
              <input
                class={field}
                type="password"
                autocomplete="off"
                placeholder={state().omnirouteKey ? "Leave empty to keep the saved key" : "OmniRoute API key"}
                value={omnirouteKey()}
                onInput={(event) => setOmnirouteKey(event.currentTarget.value)}
              />
            </section>

            <div class="flex flex-wrap items-center gap-3">
              <button type="button" class={button} disabled={busy() || deepaiBusy()} onClick={() => void save()}>
                {busy() ? "Saving…" : "Save providers"}
              </button>
              <Show when={note()}>
                <span
                  class="text-13-regular"
                  classList={{ "text-v2-text-text-muted": note()?.ok, "text-v2-state-fg-danger": note()?.ok === false }}
                  role="status"
                >
                  {note()?.text}
                </span>
              </Show>
            </div>
          </div>
        </DialogBody>
      </Dialog>
    </Show>
  )
}
