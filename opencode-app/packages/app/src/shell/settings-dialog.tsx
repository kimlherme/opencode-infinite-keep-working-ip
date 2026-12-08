import { createSignal, For, Match, onMount, Show, Switch as SwitchCase } from "solid-js"
import type { JSX } from "solid-js"
import { Dialog, DialogBody, DialogHeader, DialogTitleGroup } from "@opencode/ui/dialog"
import { Select } from "@opencode/ui/select"
import { Switch } from "@opencode/ui/switch"
import { useTheme, type ColorScheme } from "@opencode/ui/theme/context"
import { useSettings } from "@/settings/model"
import { soundOptions } from "@/settings/general/controllers"
import { usePlatform } from "@/runtime/platform/platform"
import {
  channelOf,
  customId,
  CustomSoundError,
  getCustomSound,
  removeCustomSound,
  storeCustomSound,
  type Channel,
} from "@/shell/notifications/custom-sound"
import { playSoundById } from "@/shell/notifications/sound"
import { clearBackground, exportLook, getAccentColor, getBackground, importLook, resetLook, setAccentColor, setBackgroundBlur, setBackgroundFit, setBackgroundPaused, getComposerBorder, getComposerColor, getComposerOpacity, getDialogOpacity, getRainbow, getRecoveryColor, getRecoveryOpacity, getTextColor, setBackgroundFile, setBackgroundOpacity, setComposerBorder, setComposerColor, setComposerOpacity, setDialogOpacity, setRainbow, setRecoveryColor, setRecoveryOpacity, setTextColor, type RainbowTarget } from "@/shell/infinite-look"
import { createAppearanceSettingsController } from "@/settings/general/controllers"
import { readHistory } from "@/shell/infinite-history"
import { advancedMode, dictation, setAdvancedMode, setAutoRotate, setDictation, setVerboseStatus, verboseStatus } from "@/shell/infinite-state"

type Tab = "basic" | "advanced" | "personalization"

const tabs: { id: Tab; label: string }[] = [
  { id: "basic", label: "Basic" },
  { id: "advanced", label: "Advanced" },
  { id: "personalization", label: "Personalization" },
]
const schemes: ColorScheme[] = ["system", "light", "dark"]

const chip = (active: boolean) =>
  `px-4 py-2 rounded-xl text-13-regular transition-colors disabled:opacity-50 ${active ? "bg-v2-background-bg-accent text-v2-text-text-base" : "bg-v2-background-bg-layer-02 text-v2-text-text-muted hover:bg-v2-overlay-simple-overlay-hover"}`

const field =
  "w-full px-3.5 py-2.5 rounded-xl text-13-regular bg-v2-background-bg-layer-02 text-v2-text-text-base border border-v2-border-border-muted focus:outline-none focus:border-v2-background-bg-accent"

// A bordered group with a title and one line saying what it does. Every tab uses it, so the dialog reads the same everywhere.
function Card(props: { title: string; hint?: string; children: JSX.Element }) {
  return (
    <section class="group flex flex-col gap-4 rounded-2xl border border-v2-border-border-muted bg-v2-background-bg-layer-01 p-5 transition-colors hover:border-v2-border-border-base">
      <div class="flex flex-col gap-1">
        <h3 class="text-13-medium text-v2-text-text-base">{props.title}</h3>
        <Show when={props.hint}>
          <p class="text-12-regular leading-relaxed text-v2-text-text-faint">{props.hint}</p>
        </Show>
      </div>
      {props.children}
    </section>
  )
}

// One setting that is on or off: the words on the left, the switch on the right. Same shape for every boolean.
function ToggleRow(props: { title: string; hint?: string; checked: boolean; onChange: (next: boolean) => void; disabled?: boolean }) {
  return (
    <div class="flex items-start justify-between gap-6 rounded-xl bg-v2-background-bg-layer-02 px-4 py-3">
      <div class="flex min-w-0 flex-col gap-0.5">
        <span class="text-13-medium text-v2-text-text-base">{props.title}</span>
        <Show when={props.hint}>
          <span class="text-12-regular leading-relaxed text-v2-text-text-faint">{props.hint}</span>
        </Show>
      </div>
      <div class="pt-0.5">
        <Switch checked={props.checked} disabled={props.disabled} hideLabel onChange={props.onChange}>
          {props.title}
        </Switch>
      </div>
    </div>
  )
}

// Basic: what most people need. Advanced: proxies and VPN locations. Themes: colors, mode and the background picture.
// `tab` opens on that tab; Advanced only while Advanced mode shows it.
export function SettingsDialog(props: { tab?: Tab } = {}) {
  const [tab, setTab] = createSignal<Tab>(props.tab === "advanced" && !advancedMode() ? "basic" : (props.tab ?? "basic"))
  let content: HTMLDivElement | undefined
  // The Advanced tab only exists in advanced mode; turning the mode off from it goes back to Basic.
  const visibleTabs = () => tabs.filter((item) => item.id !== "advanced" || advancedMode())
  const selectTab = (next: Tab) => {
    setTab(next)
    content?.scrollTo({ top: 0 })
  }
  const toggleAdvanced = () => {
    if (advancedMode()) {
      selectTab("basic")
      setAdvancedMode(false)
    } else setAdvancedMode(true)
  }
  // The saved size belongs to the window, not to the Personalization tab that edits it.
  onMount(() => sizeContainer(readSize()))
  return (
    <Dialog size="wide" resizable containerClass="infinite-settings">
      <DialogHeader>
        <DialogTitleGroup title="Settings" description="Connection and appearance. Basic has what most people need." />
      </DialogHeader>
      <DialogBody class="min-h-0">
        <div class="flex min-h-0 flex-1 flex-col">
          <div class="shrink-0 px-6 pb-3 pt-2">
            <div class="flex max-w-full gap-1 self-start overflow-x-auto rounded-2xl border border-v2-border-border-muted bg-v2-background-bg-layer-01 p-1" role="tablist" aria-label="Settings sections">
              <For each={visibleTabs()}>
                {(item) => (
                  <button
                    type="button"
                    role="tab"
                    aria-selected={tab() === item.id}
                    class="shrink-0 px-5 py-2 rounded-xl text-13-regular transition-colors"
                    classList={{
                      "bg-v2-background-bg-accent text-v2-text-text-base shadow-sm": tab() === item.id,
                      "text-v2-text-text-muted hover:bg-v2-overlay-simple-overlay-hover hover:text-v2-text-text-base": tab() !== item.id,
                    }}
                    onClick={() => selectTab(item.id)}
                  >
                    {item.label}
                  </button>
                )}
              </For>
            </div>
          </div>
          <div ref={content} class="flex min-h-0 flex-1 flex-col gap-6 overflow-y-auto px-6 pb-6 pt-1">
            <SwitchCase>
            <Match when={tab() === "basic"}>
              <div class="flex flex-col gap-5">
                <Card title="Advanced mode" hint="Off: only Auto and None show in the bottom bar.">
                  <ToggleRow
                    title="Show every connection"
                    hint="Adds WARP, Tor, Proxy, SOCKS5, Psiphon, Lantern, URnetwork, Mullvad and Windscribe, plus the Advanced tab."
                    checked={advancedMode()}
                    onChange={() => toggleAdvanced()}
                  />
                </Card>
                <BasicSection />
                <Card title="Status detail" hint="The text in the bottom-right corner of the bottom bar.">
                  <ToggleRow
                    title="Full detail"
                    hint="On: IP, timings and what was resumed. Off: the connection and a one-word state."
                    checked={verboseStatus()}
                    onChange={(next) => setVerboseStatus(next)}
                  />
                </Card>
                <Show when={usePlatform().infinite?.dictate}>
                  <Card title="Voice dictation" hint="Windows voice typing (Win+H) inside the message box. Press Enter yourself to send.">
                    <ToggleRow
                      title="Microphone next to Send"
                      hint="Talk and your words are typed into the message you are writing."
                      checked={dictation().on}
                      onChange={(next) => setDictation({ on: next })}
                    />
                  </Card>
                </Show>
              </div>
            </Match>
            <Match when={tab() === "advanced"}>
              <div class="flex flex-col gap-5">
                <WarpEngineSection />
                <Card
                  title="Proxies"
                  hint="One proxy or a whole list: host:port, host:port:user:password or http://user:password@host:port, separated by lines, spaces or commas. HTTP proxies only; SOCKS5 goes in its own box below. A rotating proxy goes in the list too. Empty means the free list. Used by the Proxy choice in the bottom bar."
                >
                  <div class="flex flex-col gap-6">
                    <ProxySection />
                    <ChangeIpSection />
                  </div>
                </Card>
                <Card
                  title="SOCKS5 servers"
                  hint="What the SOCKS5 choice in the bottom bar connects through: host:port, host:port:user:password, socks5://host:port or socks5://user:password@host:port, one per line. They are only reachable from this computer."
                >
                  <SocksSection />
                </Card>
                <Card title="Used IPs" hint="Moving to another route when this one runs out of clean IPs is what Auto does.">
                  <UsedIpsSection />
                </Card>
                <Card title="VPN locations" hint="Mullvad or Windscribe locations to switch between, separated by commas. Empty means the defaults.">
                  <VpnLocationsSection />
                </Card>
              </div>
            </Match>
            <Match when={tab() === "personalization"}>
              {/* Keyed on the look's version so Import and Reset redraw every control with the new values. */}
              <Show when={lookVersion()} keyed>
                {(_version) => (
              <div class="flex flex-col gap-5">
                <Card title="Theme" hint="Applied at once, so you can judge it live.">
                  <ThemeSection />
                </Card>
                <Card title="Rainbow moves" hint="Only for the Rainbow theme: which part changes color.">
                  <RainbowSection />
                </Card>
                <Card title="Font" hint="Any font installed on this computer. Empty means the default.">
                  <FontSection />
                </Card>
                <Card title="Size" hint="Makes the whole app bigger or smaller.">
                  <SizeSection />
                </Card>
                <Card title="Motion" hint="Turn off the moving parts of the interface.">
                  <MotionSection />
                </Card>
                <SoundsSection />
                <Card title="Settings window" hint="How solid this window is. Lower shows more of what is behind it.">
                  <DialogOpacitySection />
                </Card>
                <Card
                  title="Window size"
                  hint="Width and height in pixels. Dragging any edge or corner of this window does the same."
                >
                  <WindowSizeSection />
                </Card>
                <Card title="Background" hint="Your own picture or video behind the window. It is kept in this app only.">
                  <BackgroundSection />
                </Card>
                <Card title="Text color" hint="One color for all the text, over any theme.">
                  <TextColorSection />
                </Card>
                <Card title="Composer box" hint="Color and transparency of the box where you write messages.">
                  <ComposerBoxSection />
                </Card>
                <Card title="Changing-IP box" hint="Color and transparency of the notice shown while the exit IP is changing.">
                  <RecoveryBoxSection />
                </Card>
                <Card title="Accent color" hint="Links, highlights and accented icons, over any theme.">
                  <AccentColorSection />
                </Card>
                <Card
                  title="Your look"
                  hint="Save every look setting to a file, load one, or go back to the defaults. The background file itself is not copied."
                >
                  <LookFileSection />
                </Card>
              </div>
                )}
              </Show>
            </Match>
            </SwitchCase>
          </div>
        </div>
      </DialogBody>
    </Dialog>
  )
}

type SoundChannel = Channel

const channels: { id: SoundChannel; title: string; hint: string }[] = [
  { id: "agent", title: "Response ready", hint: "The assistant finished answering." },
  { id: "permissions", title: "Permission asked", hint: "A tool needs your approval." },
  { id: "questions", title: "Question asked", hint: "The assistant is waiting for an answer." },
  { id: "errors", title: "Error", hint: "A turn ended in an error." },
]

// A readable name for a bundled id: "bip-bop-03" reads "bip bop 03".
const presetName = (label: string) =>
  label
    .replace(/^sound\.option\./, "")
    .replace(/(\d+)$/, " $1")
    .replace(/-/g, " ")
    .replace(/^./, (first) => first.toUpperCase())

// The four events that make a sound, each with its own switch, its own preset and its own file.
function SoundsSection() {
  const settings = useSettings()

  return (
    <section class="flex flex-col gap-5">
      <Card title="Sound per event" hint="Each event has its own switch and its own sound. Everything stays on this computer.">
        <div class="flex flex-col gap-3">
          <For each={channels}>{(channel) => <SoundChannelRow channel={channel} settings={settings} />}</For>
        </div>
      </Card>
      <Card title="Interface sounds" hint="The small blips of the interface itself, separate from the notifications above.">
        <ToggleRow
          title="Interface sounds"
          hint="Clicks and confirmations inside the app."
          checked={settings.sounds.interfaceEnabled()}
          onChange={(next) => settings.sounds.setInterfaceEnabled(next)}
        />
      </Card>
    </section>
  )
}

function SoundChannelRow(props: {
  channel: { id: SoundChannel; title: string; hint: string }
  settings: ReturnType<typeof useSettings>
}) {
  const [note, setNote] = createSignal<{ ok: boolean; text: string } | undefined>()
  let file: HTMLInputElement | undefined
  const key = props.channel.id

  const sounds = () => props.settings.sounds
  const enabled = () => sounds()[`${key}Enabled`]()
  const current = () => sounds()[key]()
  const stored = () => (channelOf(current()) === key ? getCustomSound(key) : undefined)

  const pick = async (picked: File | undefined) => {
    if (!picked) return
    try {
      const sound = await storeCustomSound(key, picked)
      sounds().setEnabled(key, true)
      sounds().set(key, customId(key))
      setNote({ ok: true, text: `Using ${sound.name}.` })
      void playSoundById(customId(key))
    } catch (error) {
      setNote({ ok: false, text: error instanceof CustomSoundError ? error.message : "That file could not be used." })
    }
  }

  return (
    <div class="flex flex-col gap-3 rounded-xl bg-v2-background-bg-layer-02 px-4 py-3">
      <div class="flex items-start justify-between gap-6">
        <div class="flex min-w-0 flex-col gap-0.5">
          <span class="text-13-medium text-v2-text-text-base">{props.channel.title}</span>
          <span class="text-12-regular leading-relaxed text-v2-text-text-faint">{props.channel.hint}</span>
        </div>
        <Switch checked={enabled()} hideLabel onChange={(next) => sounds().setEnabled(key, next)}>
          {props.channel.title}
        </Switch>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <div class="min-w-56 flex-1">
          <Show
            when={stored()}
            fallback={
              <Select
                options={soundOptions}
                current={soundOptions.find((option) => option.id === current())}
                value={(option) => option.id}
                label={(option) => (option.id === "none" ? "None" : presetName(option.label))}
                onSelect={(option) => option && sounds().set(key, option.id)}
                placement="bottom-start"
                gutter={6}
              />
            }
          >
            {(sound) => (
              <div class="flex items-center gap-2 rounded-xl border border-v2-border-border-muted bg-v2-background-bg-layer-01 px-3.5 py-2.5">
                <span class="truncate text-13-regular text-v2-text-text-base">{sound().name}</span>
                <span class="shrink-0 text-11-regular text-v2-text-text-faint">your file</span>
              </div>
            )}
          </Show>
        </div>
        <button
          type="button"
          class={chip(false)}
          title="Play this sound"
          aria-label="Play this sound"
          disabled={current() === "none"}
          onClick={() => void playSoundById(current())}
        >
          <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
            <path d="M3 1.5L10 6L3 10.5V1.5Z" fill="currentColor" />
          </svg>
        </button>
        <button type="button" class={chip(false)} onClick={() => file?.click()}>
          Pick a file…
        </button>
        <button type="button" class={chip(false)} disabled={!enabled()} onClick={() => void playSoundById(current())}>
          Test
        </button>
        <Show when={stored()}>
          <button
            type="button"
            class={chip(false)}
            onClick={() => {
              removeCustomSound(key)
              sounds().set(key, "none")
              sounds().setEnabled(key, false)
              setNote({ ok: true, text: "Your file was removed." })
            }}
          >
            Remove
          </button>
        </Show>
        <input
          ref={file}
          type="file"
          accept="audio/*"
          class="hidden"
          onChange={(event) => {
            const picked = event.currentTarget.files?.[0]
            event.currentTarget.value = ""
            void pick(picked)
          }}
        />
      </div>
      <Show when={note()}>
        {(item) => (
          <span class="flex items-center gap-2 text-12-regular text-v2-text-text-muted" role="status">
            <span class="size-2 shrink-0 rounded-full" classList={{ "bg-green-500": item().ok, "bg-v2-state-fg-danger": !item().ok }} />
            <span class="truncate">{item().text}</span>
          </span>
        )}
      </Show>
    </div>
  )
}

function ProxySection() {
  const infinite = usePlatform().infinite
  const [custom, setCustom] = createSignal("")
  const [url, setUrl] = createSignal("")
  const [note, setNote] = createSignal<{ ok: boolean; text: string } | undefined>()
  const [busy, setBusy] = createSignal(false)
  let file: HTMLInputElement | undefined
  onMount(() => void infinite?.getOptions().then((options) => setCustom(options.custom)))

  const append = (text: string) => setCustom((current) => `${current.trim()}\n${text}`.trim())

  // A URL that ends in a port is a proxy itself; any other URL is a list to download.
  const addUrl = async () => {
    const value = url().trim()
    if (!infinite || !value || busy()) return
    if (/:\d{1,5}\/?$/.test(value)) {
      append(value)
      setUrl("")
      return setNote({ ok: true, text: "Proxy added to the list. Press Save to use it." })
    }
    setBusy(true)
    setNote({ ok: true, text: "Downloading the list…" })
    try {
      const fetched = await infinite.fetchList(value)
      if (!fetched.ok) return setNote({ ok: false, text: "Could not download that URL (check the address and that it is plain text)." })
      append(fetched.text)
      setUrl("")
      setNote({ ok: true, text: "List downloaded and added. Press Save to use it." })
    } finally {
      setBusy(false)
    }
  }

  // The service reads its proxy only when it starts, so a change while Proxy is active re-applies the mode.
  const save = async (value: string) => {
    if (!infinite || busy()) return
    setBusy(true)
    setNote({ ok: true, text: "Saving…" })
    try {
      const options = await infinite.getOptions()
      const saved = await infinite.setOptions({ ...options, custom: value })
      setCustom(saved.custom)
      const count = saved.custom ? saved.custom.split("\n").length : 0
      const skipped = value.split(/[\s,;]+/).filter(Boolean).length - count
      const kept = `${count} ${count === 1 ? "proxy" : "proxies"}${skipped > 0 ? `, ${skipped} invalid skipped` : ""}`
      if ((await infinite.getMode()) !== "PROXY")
        return setNote({ ok: true, text: count ? `Saved ${kept}. Used when you pick Proxy.` : "Saved. Proxy uses the free list." })
      setNote({ ok: true, text: "Testing the proxies…" })
      const applied = await infinite.setMode("PROXY")
      window.dispatchEvent(new Event("infinite-connection"))
      setNote({ ok: applied.ok, text: applied.ok ? `Active. ${applied.message}` : applied.message })
    } catch (error) {
      setNote({ ok: false, text: error instanceof Error ? error.message : String(error) })
    } finally {
      setBusy(false)
    }
  }

  return (
    <section class="flex flex-col gap-5">
      <div class="flex flex-col gap-2">
        <h3 class="text-13-medium text-v2-text-text-base">From a file</h3>
        <div class="flex items-center gap-3">
          <button type="button" class={chip(false)} disabled={busy()} onClick={() => file?.click()}>
            Choose file…
          </button>
          <span class="text-12-regular text-v2-text-text-faint">.txt, .csv or .list, one proxy per line</span>
        </div>
        <input
          ref={file}
          type="file"
          accept=".txt,.csv,.list,text/plain"
          class="hidden"
          onChange={async (event) => {
            const picked = event.currentTarget.files?.[0]
            event.currentTarget.value = ""
            if (!picked) return
            const text = await picked.text()
            append(text)
            setNote({ ok: true, text: `Loaded ${picked.name}. Press Save to use it.` })
          }}
        />
      </div>

      <div class="flex flex-col gap-2">
        <h3 class="text-13-medium text-v2-text-text-base">From a URL</h3>
        <div class="flex gap-2">
          <input
            type="text"
            class={field}
            placeholder="https://example.com/proxies.txt  or  http://host:3128"
            spellcheck={false}
            autocomplete="off"
            value={url()}
            onInput={(event) => setUrl(event.currentTarget.value)}
            onKeyDown={(event) => event.key === "Enter" && void addUrl()}
          />
          <button type="button" class={chip(false)} disabled={busy() || !url().trim()} onClick={() => void addUrl()}>
            Add
          </button>
        </div>
      </div>

      <div class="flex flex-col gap-2">
        <h3 class="text-13-medium text-v2-text-text-base">Your list</h3>
        <textarea
          rows={7}
          class={`${field} font-mono resize-y`}
          placeholder={"127.0.0.1:8080\nhttp://user:password@host:3128"}
          spellcheck={false}
          autocomplete="off"
          value={custom()}
          onInput={(event) => setCustom(event.currentTarget.value)}
        />
      </div>

      <div class="flex items-center gap-3 flex-wrap">
        <button type="button" class={chip(true)} disabled={busy()} onClick={() => void save(custom())}>
          Save
        </button>
        <button type="button" class={chip(false)} disabled={busy()} onClick={() => void save("")}>
          Use free list
        </button>
        <Show when={note()}>
          {(item) => (
            <span class="flex items-center gap-2 min-w-0 text-12-regular text-v2-text-text-muted" role="status">
              <span class="size-2 shrink-0 rounded-full" classList={{ "bg-green-500": item().ok, "bg-v2-state-fg-danger": !item().ok }} />
              <span class="truncate">{item().text}</span>
            </span>
          )}
        </Show>
      </div>
      <p class="text-12-regular text-v2-text-text-faint">
        With a list, Auto-rotate moves to another proxy of it. A single proxy cannot change the IP unless the provider rotates it.
      </p>
    </section>
  )
}

// Which WARP the app drives: Cloudflare's own client, the tunnel built into OpenCode, or whichever is there.
function WarpEngineSection() {
  const infinite = usePlatform().infinite
  const [engine, setEngine] = createSignal<"auto" | "client" | "builtin">("auto")
  const [stable, setStable] = createSignal(false)
  const [note, setNote] = createSignal<string>()

  onMount(() =>
    void infinite?.getOptions().then((options) => {
      const value = options.warpEngine
      setEngine(value === "client" || value === "builtin" ? value : "auto")
      setStable(options.warpStable === true)
    }),
  )

  const choose = async (next: "auto" | "client" | "builtin") => {
    if (!infinite) return
    try {
      const saved = await infinite.setOptions({ ...(await infinite.getOptions()), warpEngine: next })
      setEngine(saved.warpEngine === "client" || saved.warpEngine === "builtin" ? saved.warpEngine : "auto")
      setNote(
        next === "builtin"
          ? "Built-in tunnel selected. Pick WARP in the bottom bar to use it."
          : next === "client"
            ? "Cloudflare app selected. It is used when installed; otherwise the built-in tunnel is used."
            : "Saved. The app is used when it is installed, the tunnel otherwise.",
      )
    } catch (error) {
      setNote(error instanceof Error ? error.message : String(error))
    }
  }

  const toggleStable = async (next: boolean) => {
    if (!infinite) return
    try {
      const saved = await infinite.setOptions({ ...(await infinite.getOptions()), warpStable: next })
      setStable(saved.warpStable === true)
      setNote("Saved. Turn WARP off and on again to apply it.")
    } catch (error) {
      setNote(error instanceof Error ? error.message : String(error))
    }
  }

  return (
    <Card title="WARP" hint="Two ways to reach Cloudflare: their app, or the tunnel that ships inside OpenCode.">
      <div class="flex flex-col gap-3">
        <For
          each={[
            { id: "auto" as const, title: "Automatic", hint: "The Cloudflare app when it is installed, the built-in tunnel otherwise." },
            { id: "builtin" as const, title: "Built into OpenCode", hint: "Nothing to install: the tunnel registers itself and changes the IP on rotation." },
            { id: "client" as const, title: "Cloudflare app", hint: "Uses the installed WARP client and its proxy on port 40000; falls back to the built-in tunnel if it is absent." },
          ]}
        >
          {(option) => (
            <button
              type="button"
              class="flex items-start gap-3 rounded-xl bg-v2-background-bg-layer-02 px-4 py-3 text-left transition-colors hover:bg-v2-overlay-simple-overlay-hover"
              onClick={() => void choose(option.id)}
            >
              <span
                class="mt-0.5 size-4 shrink-0 rounded-full border"
                classList={{
                  "border-v2-background-bg-accent bg-v2-background-bg-accent": engine() === option.id,
                  "border-v2-border-border-base": engine() !== option.id,
                }}
              />
              <span class="flex min-w-0 flex-col gap-0.5">
                <span class="text-13-medium text-v2-text-text-base">{option.title}</span>
                <span class="text-12-regular leading-relaxed text-v2-text-text-faint">{option.hint}</span>
              </span>
            </button>
          )}
        </For>
        <ToggleRow
          title="Reinforced WARP for restrictive networks"
          hint="Fixes WARP dropping on some Wi-Fi networks: more Cloudflare endpoints and tighter timings. Off keeps the previous behavior."
          checked={stable()}
          onChange={(next) => void toggleStable(next)}
        />
        <Show when={note()}>{(value) => <span class="text-12-regular text-v2-text-text-muted">{value()}</span>}</Show>
      </div>
    </Card>
  )
}

function UsedIpsSection() {
  const infinite = usePlatform().infinite
  const [burned, setBurned] = createSignal(0)
  const [note, setNote] = createSignal<string>()
  onMount(() => void infinite?.getOptions().then((options) => setBurned(options.burned)))

  const forget = async () => {
    if (!infinite) return
    const done = await infinite.clearBurned()
    setBurned((await infinite.getOptions()).burned)
    setNote(done.message)
  }

  return (
    <section class="flex flex-col gap-3">
      <div class="flex items-center gap-3">
        <button type="button" class={chip(false)} onClick={() => void forget()}>
          Forget {burned()} used {burned() === 1 ? "IP" : "IPs"}
        </button>
        <Show when={note()}>{(value) => <span class="text-12-regular text-v2-text-text-muted">{value()}</span>}</Show>
      </div>
      <p class="text-12-regular text-v2-text-text-muted">
        A rotation never hands out an IP this run already used. Short lists start over on their own once every entry was
        used; forget them here to allow a known good one right away.
      </p>
    </section>
  )
}

function SocksSection() {
  const infinite = usePlatform().infinite
  const [text, setText] = createSignal("")
  const [note, setNote] = createSignal<string>()
  onMount(() => void infinite?.getOptions().then((options) => setText(options.socks)))

  const save = async () => {
    if (!infinite) return
    try {
      const options = await infinite.getOptions()
      const saved = await infinite.setOptions({ ...options, socks: text() })
      setText(saved.socks)
      const count = saved.socks ? saved.socks.split("\n").length : 0
      if ((await infinite.getMode()) === "SOCKS") {
        const applied = await infinite.setMode("SOCKS")
        window.dispatchEvent(new Event("infinite-connection"))
        return setNote(applied.ok ? `Active. ${applied.message}` : applied.message)
      }
      setNote(count ? `Saved ${count} ${count === 1 ? "server" : "servers"}. Used when you pick SOCKS5.` : "Cleared.")
    } catch (error) {
      setNote(error instanceof Error ? error.message : String(error))
    }
  }

  return (
    <section class="flex flex-col gap-3">
      <textarea
        rows={5}
        class={`${field} font-mono resize-y`}
        placeholder={"host:port\nsocks5://user:password@host:1080"}
        spellcheck={false}
        autocomplete="off"
        value={text()}
        onInput={(event) => setText(event.currentTarget.value)}
      />
      <div class="flex items-center gap-3">
        <button type="button" class={chip(true)} onClick={() => void save()}>
          Save
        </button>
        <Show when={note()}>{(value) => <span class="text-12-regular text-v2-text-text-muted">{value()}</span>}</Show>
      </div>
    </section>
  )
}

// The settings window keeps its size per computer: the dragged grips write the same value these boxes show, and
// typing a number applies it at once.
const SIZE_KEY = "opencode.infinite.settings-size"
const SIZE_DEFAULT = { width: 1120, height: 840 }
const SIZE_MIN = { width: 420, height: 320 }
// The size this window shipped with before it was made bigger counts as untouched.
const SIZE_LEGACY = { width: 720, height: 640 }

function readSize() {
  try {
    const raw = localStorage.getItem(SIZE_KEY)
    if (!raw) return SIZE_DEFAULT
    const parsed = JSON.parse(raw) as { width?: number; height?: number }
    const width = Number(parsed.width)
    const height = Number(parsed.height)
    if (!Number.isFinite(width) || !Number.isFinite(height)) return SIZE_DEFAULT
    if (width === SIZE_LEGACY.width && height === SIZE_LEGACY.height) return SIZE_DEFAULT
    return { width, height }
  } catch {
    return SIZE_DEFAULT
  }
}

// Never bigger than the app window, so the close button and the tabs stay on screen.
function sizeContainer(size: { width: number; height: number }) {
  const container = document.querySelector(".infinite-settings")
  if (!(container instanceof HTMLElement)) return
  container.style.width = `${Math.min(size.width, window.innerWidth - 32)}px`
  container.style.height = `${Math.min(size.height, window.innerHeight - 32)}px`
}

function WindowSizeSection() {
  const [size, setSize] = createSignal(readSize())
  const [note, setNote] = createSignal<string>()

  const apply = (next: { width: number; height: number }, save = true) => {
    const width = Math.max(SIZE_MIN.width, Math.round(next.width))
    const height = Math.max(SIZE_MIN.height, Math.round(next.height))
    setSize({ width, height })
    sizeContainer({ width, height })
    if (!save) return
    try {
      localStorage.setItem(SIZE_KEY, JSON.stringify({ width, height }))
    } catch {
      setNote("This size cannot be remembered on this computer.")
    }
  }

  const field =
    "w-24 rounded-lg border border-v2-border-border-muted bg-v2-background-bg-layer-02 px-3 py-2 text-13-regular text-v2-text-text-base outline-none focus:border-v2-border-border-focus"

  return (
    <div class="flex flex-col gap-2">
      <div class="flex flex-wrap items-end gap-3">
        <label class="flex flex-col gap-1 text-12-regular text-v2-text-text-faint">
          Width
          <input
            type="number"
            class={field}
            min={SIZE_MIN.width}
            value={size().width}
            onInput={(event) => apply({ ...size(), width: Number(event.currentTarget.value) })}
          />
        </label>
        <label class="flex flex-col gap-1 text-12-regular text-v2-text-text-faint">
          Height
          <input
            type="number"
            class={field}
            min={SIZE_MIN.height}
            value={size().height}
            onInput={(event) => apply({ ...size(), height: Number(event.currentTarget.value) })}
          />
        </label>
        <button
          type="button"
          class="px-3 py-2 rounded-lg text-13-regular bg-v2-background-bg-layer-02 text-v2-text-text-base hover:bg-v2-overlay-simple-overlay-hover"
          onClick={() => apply(SIZE_DEFAULT)}
        >
          Reset size
        </button>
      </div>
      <span class="text-12-regular text-v2-text-text-faint">
        Minimum {SIZE_MIN.width} × {SIZE_MIN.height}. Dragging the window's edges works too.
      </span>
      <Show when={note()}>{(value) => <span class="text-12-regular text-v2-text-text-muted">{value()}</span>}</Show>
    </div>
  )
}

function DialogOpacitySection() {
  const [value, setValue] = createSignal(getDialogOpacity())
  return (
    <label class="flex items-center gap-3 text-12-regular text-v2-text-text-muted">
      <span class="w-40 shrink-0">Window opacity {value()}%</span>
      <input
        type="range"
        min="0"
        max="100"
        value={value()}
        class="flex-1"
        onInput={(event) => {
          setDialogOpacity(Number(event.currentTarget.value))
          setValue(getDialogOpacity())
        }}
      />
    </label>
  )
}

// Your own picture behind the window; the opacity is how much of the normal interface color stays over it.
function BackgroundSection() {
  const [look, setLook] = createSignal(getBackground())
  const [note, setNote] = createSignal<string | undefined>()
  let file: HTMLInputElement | undefined
  const refresh = () => setLook(getBackground())

  return (
    <div class="flex flex-col gap-2">
      <h3 class="text-13-medium text-v2-text-text-base">Background image or video</h3>
      <div class="flex items-center gap-3 flex-wrap">
        <button type="button" class={chip(false)} onClick={() => file?.click()}>
          Choose image or video…
        </button>
        <button
          type="button"
          class={chip(false)}
          disabled={!look().image}
          onClick={() => {
            clearBackground()
            refresh()
            setNote(undefined)
          }}
        >
          Remove
        </button>
        <span class="text-12-regular text-v2-text-text-faint">PNG, JPG, GIF, WebP, or an MP4/WebM video; GIFs and videos loop, videos play muted</span>
      </div>
      <input
        ref={file}
        type="file"
        accept="image/*,video/mp4,video/webm,video/quicktime"
        class="hidden"
        onChange={async (event) => {
          const picked = event.currentTarget.files?.[0]
          event.currentTarget.value = ""
          if (!picked) return
          setNote((await setBackgroundFile(picked)) ?? undefined)
          refresh()
        }}
      />
      <Show when={look().image}>
        <label class="flex items-center gap-3 text-12-regular text-v2-text-text-muted">
          <span class="w-40 shrink-0">Interface opacity {look().opacity}%</span>
          <input
            type="range"
            min="0"
            max="100"
            value={look().opacity}
            class="flex-1"
            onInput={(event) => {
              setBackgroundOpacity(Number(event.currentTarget.value))
              refresh()
            }}
          />
        </label>
        <span class="text-12-regular text-v2-text-text-faint">
          Every panel, bar, card, button and field over the background follows this.
        </span>
        <label class="flex items-center gap-3 text-12-regular text-v2-text-text-muted">
          <span class="w-40 shrink-0">Background blur {look().blur}%</span>
          <input
            type="range"
            min="0"
            max="100"
            value={look().blur}
            class="flex-1"
            onInput={(event) => {
              setBackgroundBlur(Number(event.currentTarget.value))
              refresh()
            }}
          />
        </label>
        <div class="flex items-center gap-3 flex-wrap text-12-regular text-v2-text-text-muted">
          <span class="w-40 shrink-0">Fit</span>
          <button
            type="button"
            class={chip(look().fit === "fill")}
            onClick={() => {
              setBackgroundFit("fill")
              refresh()
            }}
          >
            Fill the window
          </button>
          <button
            type="button"
            class={chip(look().fit === "fit")}
            onClick={() => {
              setBackgroundFit("fit")
              refresh()
            }}
          >
            Show all of it
          </button>
          <Show when={look().image === "video"}>
            <button
              type="button"
              class={chip(false)}
              onClick={() => {
                setBackgroundPaused(!look().paused)
                refresh()
              }}
            >
              {look().paused ? "Play video" : "Pause video"}
            </button>
          </Show>
        </div>
      </Show>
      <Show when={note()}>{(text) => <span class="text-12-regular text-v2-state-fg-danger">{text()}</span>}</Show>
    </div>
  )
}

// One color for all the text, over any theme; without it the theme decides (and Rainbow makes the text flow).
const [lookVersion, setLookVersion] = createSignal(1)

const VIVID: [string, string][] = [
  ["Red", "#ef4444"],
  ["Orange", "#f97316"],
  ["Amber", "#f59e0b"],
  ["Green", "#22c55e"],
  ["Teal", "#14b8a6"],
  ["Sky", "#0ea5e9"],
  ["Blue", "#3b82f6"],
  ["Violet", "#8b5cf6"],
  ["Purple", "#a855f7"],
  ["Pink", "#ec4899"],
]
const NEUTRALS: [string, string][] = [
  ["White", "#ffffff"],
  ["Snow", "#f4f4f5"],
  ["Silver", "#d4d4d8"],
  ["Gray", "#a1a1aa"],
  ["Slate", "#71717a"],
  ["Graphite", "#3f3f46"],
  ["Charcoal", "#27272a"],
  ["Black", "#000000"],
  ["Cream", "#fef3c7"],
  ["Mint", "#d1fae5"],
]
const DARKS: [string, string][] = [
  ["Black", "#000000"],
  ["Charcoal", "#1e1e1e"],
  ["Graphite", "#27272a"],
  ["Slate", "#1e293b"],
  ["Navy", "#172554"],
  ["Forest", "#14532d"],
  ["Teal", "#134e4a"],
  ["Plum", "#3b0764"],
  ["Wine", "#4a1230"],
  ["Brown", "#431407"],
]

function Swatches(props: { colors: [string, string][]; value: string; onPick: (value: string) => void }) {
  return (
    <div class="flex items-center gap-1.5 flex-wrap">
      <For each={props.colors}>
        {([name, hex]) => (
          <button
            type="button"
            aria-label={name}
            title={name}
            aria-pressed={props.value.toLowerCase() === hex}
            class="size-6 rounded-full border border-v2-border-border-base cursor-pointer"
            classList={{
              "ring-2 ring-offset-1 ring-v2-text-text-base ring-offset-v2-background-bg-base":
                props.value.toLowerCase() === hex,
            }}
            style={{ background: hex }}
            onClick={() => props.onPick(hex)}
          />
        )}
      </For>
    </div>
  )
}

function AccentColorSection() {
  const [color, setColor] = createSignal(getAccentColor())
  const pick = (value: string) => {
    setAccentColor(value)
    setColor(getAccentColor())
  }
  return (
    <div class="flex items-center gap-3 flex-wrap">
      <Swatches colors={VIVID} value={color()} onPick={pick} />
      <input
        type="color"
        title="Custom"
        aria-label="Accent color"
        class="h-9 w-14 rounded-lg bg-transparent cursor-pointer"
        value={color() || "#60a5fa"}
        onInput={(event) => pick(event.currentTarget.value)}
      />
      <button type="button" class={chip(false)} disabled={!color()} onClick={() => pick("")}>
        Use the theme's
      </button>
      <span class="text-12-regular text-v2-text-text-faint">{color() ? `${color()} on every theme` : "The theme's own accent"}</span>
    </div>
  )
}

function LookFileSection() {
  const [note, setNote] = createSignal<string | undefined>()
  let file: HTMLInputElement | undefined
  return (
    <div class="flex flex-col gap-2">
      <div class="flex items-center gap-3 flex-wrap">
        <button type="button" class={chip(false)} onClick={() => exportLook()}>
          Export…
        </button>
        <button type="button" class={chip(false)} onClick={() => file?.click()}>
          Import…
        </button>
        <button
          type="button"
          class={chip(false)}
          onClick={() => {
            resetLook()
            setLookVersion((value) => value + 1)
          }}
        >
          Reset look
        </button>
      </div>
      <input
        ref={file}
        type="file"
        accept=".json,application/json"
        class="hidden"
        onChange={async (event) => {
          const picked = event.currentTarget.files?.[0]
          event.currentTarget.value = ""
          if (!picked) return
          const error = await importLook(picked)
          setNote(error)
          if (!error) setLookVersion((value) => value + 1)
        }}
      />
      <Show when={note()}>{(text) => <span class="text-12-regular text-v2-state-fg-danger">{text()}</span>}</Show>
    </div>
  )
}

function TextColorSection() {
  const [color, setColor] = createSignal(getTextColor())
  const pick = (value: string) => {
    setTextColor(value)
    setColor(getTextColor())
  }

  return (
    <div class="flex flex-col gap-2">
      <h3 class="text-13-medium text-v2-text-text-base">Text color</h3>
      <div class="flex items-center gap-3 flex-wrap">
        <Swatches colors={NEUTRALS} value={color()} onPick={pick} />
        <input
          type="color"
          title="Custom"
          aria-label="Text color"
          class="h-9 w-14 rounded-lg bg-transparent cursor-pointer"
          value={color() || "#ffffff"}
          onInput={(event) => pick(event.currentTarget.value)}
        />
        <button type="button" class={chip(false)} disabled={!color()} onClick={() => pick("")}>
          Use the theme's
        </button>
        <span class="text-12-regular text-v2-text-text-faint">
          {color() ? `${color()} on every theme` : "The theme's own colors; the Rainbow theme changes them when its target is Text"}
        </span>
      </div>
    </div>
  )
}

function ComposerBoxSection() {
  const [color, setColor] = createSignal(getComposerColor())
  const [opacity, setOpacity] = createSignal(getComposerOpacity())
  const [border, setBorder] = createSignal(getComposerBorder())
  const pick = (value: string) => {
    setComposerColor(value)
    setColor(getComposerColor())
  }
  const pickBorder = (value: string) => {
    setComposerBorder(value)
    setBorder(getComposerBorder())
  }
  return (
    <div class="flex flex-col gap-3">
      <div class="flex items-center gap-3 flex-wrap">
        <Swatches colors={DARKS} value={color()} onPick={pick} />
        <input
          type="color"
          title="Custom"
          aria-label="Composer box color"
          class="h-9 w-14 rounded-lg bg-transparent cursor-pointer"
          value={color() || "#1e1e1e"}
          onInput={(event) => pick(event.currentTarget.value)}
        />
        <button type="button" class={chip(false)} disabled={!color()} onClick={() => pick("")}>
          Use the theme's
        </button>
        <span class="text-12-regular text-v2-text-text-faint">
          {color() ? `${color()} on the composer` : "The theme's own color"}
        </span>
      </div>
      <div class="flex items-center gap-3 flex-wrap">
        <Swatches colors={VIVID} value={border()} onPick={pickBorder} />
        <input
          type="color"
          title="Custom"
          aria-label="Composer outline color"
          class="h-9 w-14 rounded-lg bg-transparent cursor-pointer"
          value={border() || "#7c5cff"}
          onInput={(event) => pickBorder(event.currentTarget.value)}
        />
        <button type="button" class={chip(false)} disabled={!border()} onClick={() => pickBorder("")}>
          No outline
        </button>
        <span class="text-12-regular text-v2-text-text-faint">
          {border() ? `${border()} outline around the composer` : "No outline"}
        </span>
      </div>
      <label class="flex items-center gap-3 text-12-regular text-v2-text-text-muted">
        <span class="w-40 shrink-0">Box opacity {opacity()}%</span>
        <input
          type="range"
          min="0"
          max="100"
          value={opacity()}
          class="flex-1"
          onInput={(event) => {
            setComposerOpacity(Number(event.currentTarget.value))
            setOpacity(getComposerOpacity())
          }}
        />
      </label>
    </div>
  )
}

function RecoveryBoxSection() {
  const [color, setColor] = createSignal(getRecoveryColor())
  const [opacity, setOpacity] = createSignal(getRecoveryOpacity())
  const pick = (value: string) => {
    setRecoveryColor(value)
    setColor(getRecoveryColor())
  }
  return (
    <div class="flex flex-col gap-3">
      <div class="flex items-center gap-3 flex-wrap">
        <Swatches colors={DARKS} value={color()} onPick={pick} />
        <input
          type="color"
          title="Custom"
          aria-label="Changing-IP box color"
          class="h-9 w-14 rounded-lg bg-transparent cursor-pointer"
          value={color() || "#4a1230"}
          onInput={(event) => pick(event.currentTarget.value)}
        />
        <button type="button" class={chip(false)} disabled={!color()} onClick={() => pick("")}>
          Use the theme's
        </button>
        <span class="text-12-regular text-v2-text-text-faint">
          {color() ? `${color()} on the notice` : "The theme's danger color"}
        </span>
      </div>
      <label class="flex items-center gap-3 text-12-regular text-v2-text-text-muted">
        <span class="w-40 shrink-0">Box opacity {opacity()}%</span>
        <input
          type="range"
          min="0"
          max="100"
          value={opacity()}
          class="flex-1"
          onInput={(event) => {
            setRecoveryOpacity(Number(event.currentTarget.value))
            setOpacity(getRecoveryOpacity())
          }}
        />
      </label>
    </div>
  )
}

// Optional URL that changes the IP when opened; Proxy mode calls it before each rotation.
function ChangeIpSection() {
  const infinite = usePlatform().infinite
  const [rotateUrl, setRotateUrl] = createSignal("")
  const [note, setNote] = createSignal<string>()
  onMount(() => void infinite?.getOptions().then((options) => setRotateUrl(options.rotateUrl)))

  const save = async () => {
    if (!infinite) return
    try {
      const options = await infinite.getOptions()
      const saved = await infinite.setOptions({ ...options, rotateUrl: rotateUrl().trim() })
      setRotateUrl(saved.rotateUrl)
      setNote(saved.rotateUrl ? "Saved." : "Cleared.")
    } catch (error) {
      setNote(error instanceof Error ? error.message : String(error))
    }
  }

  return (
    <Show when={infinite}>
      <div class="flex flex-col gap-3">
        <h3 class="text-13-medium text-v2-text-text-base">Change-IP URL (optional)</h3>
        <p class="text-13-regular text-v2-text-text-muted">
          Some providers change the IP when a URL is opened. Leave empty if your proxy already changes the IP per request.
        </p>
        <input
          type="text"
          class={field}
          placeholder="https://provider.example/rotate?key=…"
          spellcheck={false}
          autocomplete="off"
          value={rotateUrl()}
          onInput={(event) => setRotateUrl(event.currentTarget.value)}
        />
        <div class="flex items-center gap-3">
          <button type="button" class={chip(true)} onClick={() => void save()}>
            Save
          </button>
          <Show when={note()}>
            <span class="text-12-regular text-v2-text-text-faint">{note()}</span>
          </Show>
        </div>
      </div>
    </Show>
  )
}

function VpnLocationsSection() {
  const infinite = usePlatform().infinite
  const [locations, setLocations] = createSignal("")
  const [note, setNote] = createSignal<string>()
  onMount(() => void infinite?.getOptions().then((options) => setLocations(options.vpnLocations)))

  const save = async () => {
    if (!infinite) return
    try {
      const options = await infinite.getOptions()
      const saved = await infinite.setOptions({ ...options, vpnLocations: locations() })
      setLocations(saved.vpnLocations)
      setNote("Saved.")
    } catch (error) {
      setNote(error instanceof Error ? error.message : String(error))
    }
  }

  return (
    <Show when={infinite}>
      <div class="flex flex-col gap-3">
        <input
          type="text"
          class={field}
          placeholder="Mullvad: se, de, nl   Windscribe: US-East, UK"
          spellcheck={false}
          autocomplete="off"
          value={locations()}
          onInput={(event) => setLocations(event.currentTarget.value)}
        />
        <div class="flex items-center gap-3">
          <button type="button" class={chip(true)} onClick={() => void save()}>
            Save
          </button>
          <Show when={note()}>
            <span class="text-12-regular text-v2-text-text-faint">{note()}</span>
          </Show>
        </div>
      </div>
    </Show>
  )
}

// Two-letter country code for the proxy pick; empty means any. Saved on blur, no extra button.
function CountryField() {
  const infinite = usePlatform().infinite
  const [country, setCountry] = createSignal("")
  const [note, setNote] = createSignal<string>()
  onMount(() => void infinite?.getOptions().then((options) => setCountry(options.country)))

  const save = async (value: string) => {
    const code = value.trim().toUpperCase()
    if (code && !/^[A-Z]{2}$/.test(code)) return setNote("Use two letters, like ES.")
    const options = await infinite?.getOptions()
    if (!options) return
    await infinite?.setOptions({ ...options, country: code })
    setCountry(code)
    setNote(code ? `Exit country set to ${code}.` : "Any country.")
  }

  return (
    <div class="flex items-center gap-3 flex-wrap">
      <input
        type="text"
        maxLength={2}
        class={`${field} w-24`}
        placeholder="Any"
        value={country()}
        spellcheck={false}
        autocomplete="off"
        onInput={(event) => setCountry(event.currentTarget.value.toUpperCase())}
        onBlur={(event) => void save(event.currentTarget.value)}
        onKeyDown={(event) => event.key === "Enter" && void save(event.currentTarget.value)}
      />
      <Show when={note()}>{(text) => <span class="text-12-regular text-v2-text-text-muted">{text()}</span>}</Show>
    </div>
  )
}

// Fast mode: skips the IP probe before "continue" (see infinite.ts hunt). Saved at once, like the country.
function FastField() {
  const infinite = usePlatform().infinite
  const [fast, setFast] = createSignal(false)
  onMount(() => void infinite?.getOptions().then((options) => setFast(options.fast)))

  const save = async (next: boolean) => {
    const options = await infinite?.getOptions()
    if (!options) return
    await infinite?.setOptions({ ...options, fast: next })
    setFast(next)
  }

  return (
    <label class="flex items-center gap-2 text-12-regular text-v2-text-text-muted">
      <input type="checkbox" checked={fast()} onChange={(event) => void save(event.currentTarget.checked)} />
      Fast mode
    </label>
  )
}

// How many IPs one Auto-rotate tries before it gives up (see infinite.ts hunt). Saved when the field is left.
function AttemptsField() {
  const infinite = usePlatform().infinite
  const [attempts, setAttempts] = createSignal(15)
  const [forever, setForever] = createSignal(false)
  const [note, setNote] = createSignal<string>()
  onMount(() =>
    void infinite?.getOptions().then((options) => {
      setAttempts(options.attempts)
      setForever(options.rotateForever === true)
    }),
  )

  const save = async (value: string) => {
    const options = await infinite?.getOptions()
    if (!options) return
    // The main process clamps it to 15-50; the field shows what was really kept.
    const kept = await infinite?.setOptions({ ...options, attempts: Number(value) })
    if (kept) setAttempts(kept.attempts)
  }

  const toggleForever = async (next: boolean) => {
    const options = await infinite?.getOptions()
    if (!options) return
    const kept = await infinite?.setOptions({ ...options, rotateForever: next })
    setForever(kept?.rotateForever === true)
    setNote(next ? "Auto-rotate will keep trying new IPs until one succeeds." : undefined)
  }

  const stopForever = async () => {
    if (!infinite) return
    const options = await infinite.getOptions()
    const kept = await infinite.setOptions({ ...options, rotateForever: false })
    setForever(kept.rotateForever === true)
    const stopped = await infinite.stop()
    setNote(stopped.message || "Stopped continuous rotation and turned the option off.")
  }

  return (
    <div class="flex flex-col gap-3">
      <label class="flex items-center gap-2 text-12-regular text-v2-text-text-muted">
        <input
          type="number"
          min="15"
          max="50"
          disabled={forever()}
          class={field.replace("w-full", "w-20")}
          value={attempts()}
          onChange={(event) => void save(event.currentTarget.value)}
        />
        IPs to try per rotation
      </label>
      <div class="flex flex-wrap items-center gap-3">
        <label class="flex items-center gap-2 text-12-regular text-v2-text-text-muted">
          <input
            type="checkbox"
            checked={forever()}
            onChange={(event) => void toggleForever(event.currentTarget.checked)}
          />
          Rotate until it works
        </label>
        <button type="button" class={chip(false)} onClick={() => void stopForever()}>
          Stop
        </button>
      </div>
      <Show when={note()}>{(text) => <span class="text-12-regular text-v2-text-text-muted">{text()}</span>}</Show>
    </div>
  )
}

function GoalRecoveryField() {
  const infinite = usePlatform().infinite
  const [autoResumeGoal, setAutoResumeGoal] = createSignal(false)
  const [note, setNote] = createSignal<string>()
  onMount(() =>
    void infinite?.getOptions().then((options) => setAutoResumeGoal(options.autoResumeGoal === true)),
  )

  const save = async (next: boolean) => {
    const options = await infinite?.getOptions()
    if (!options) return
    const kept = await infinite?.setOptions({ ...options, autoResumeGoal: next })
    setAutoResumeGoal(kept?.autoResumeGoal === true)
    setNote(
      next
        ? 'Will automatically resume a goal only when paused by "Free usage limit reached".'
        : "Auto-resume goal turned off (paused goals stay paused until you click Resume).",
    )
  }

  return (
    <div class="flex flex-col gap-2">
      <label class="flex items-center gap-2 text-12-regular text-v2-text-text-muted">
        <input
          type="checkbox"
          checked={autoResumeGoal()}
          onChange={(event) => void save(event.currentTarget.checked)}
        />
        Auto-resume goal on free limit
      </label>
      <Show when={note()}>{(text) => <span class="text-12-regular text-v2-text-text-muted">{text()}</span>}</Show>
    </div>
  )
}

// Basic: the connection itself is picked in the bottom bar. Here are the settings that change how it behaves.
// Restore defaults: free proxy list, Auto-rotate on, no background, theme text color; the theme itself is kept.
function BasicSection() {
  const infinite = usePlatform().infinite
  const [note, setNote] = createSignal<{ ok: boolean; text: string }>()
  const [busy, setBusy] = createSignal(false)

  const restore = async () => {
    if (!infinite || busy()) return
    setBusy(true)
    try {
      const options = await infinite.getOptions()
      await infinite.setOptions({ ...options, auto: true, country: "", custom: "", fast: false, rotateForever: false, autoResumeGoal: false })
      setAutoRotate(true)
      clearBackground()
      setTextColor("")
      setComposerColor("")
      setComposerBorder("")
      setRecoveryColor("")
      setNote({ ok: true, text: "Defaults restored: free proxy list, Auto-rotate on, no background, theme colors." })
    } catch (error) {
      setNote({ ok: false, text: error instanceof Error ? error.message : String(error) })
    } finally {
      setBusy(false)
    }
  }

  return (
    <div class="flex flex-col gap-5">
      <Card title="Exit country" hint="Two letters, like ES or DE, for proxies from that country. Leave empty for any country.">
        <CountryField />
      </Card>

      <Card
        title="Speed"
        hint='Fast mode sends "continue" as soon as the IP changes, without checking it first: about 3 to 4 s instead of about 7 s. If the new IP is already limited, the chat hits the limit again and rotates again.'
      >
        <FastField />
      </Card>

      <Card
        title="Auto-rotate attempts"
        hint="How many new IPs Auto-rotate tries, each checked on a temporary session, before it stops and tells you. More attempts find a free IP more often but can take longer. 15 to 50, default 15."
      >
        <AttemptsField />
      </Card>

      <Card
        title="Goal recovery"
        hint='Off by default. Resumes a paused /goal after Auto-rotate finds a working IP only when it paused from "Free usage limit reached". Manual pauses, stops, and other errors stay paused.'
      >
        <GoalRecoveryField />
      </Card>

      <Card title="Recent connection changes" hint="The last ten changes on this computer. Nothing is sent anywhere.">
        <div class="flex flex-col gap-1">
          <For each={readHistory()} fallback={<span class="text-12-regular text-v2-text-text-faint">No changes yet.</span>}>
            {(entry) => (
              <span class="text-12-regular text-v2-text-text-muted">
                {new Date(entry.at).toLocaleTimeString()} · {entry.mode} · {entry.ok ? "ok" : "failed"}
                {entry.ip ? ` · IP ${entry.ip}` : ""}
              </span>
            )}
          </For>
        </div>
      </Card>

      <Card
        title="Reset"
        hint="Puts back the free proxy list, turns Auto-rotate on and Fast mode off, and removes your background and text color."
      >
        <div class="flex items-center gap-3 flex-wrap">
          <button type="button" class={chip(false)} disabled={busy()} onClick={() => void restore()}>
            Restore defaults
          </button>
          <Show when={note()}>
            {(item) => (
              <span class="flex items-center gap-2 min-w-0 text-12-regular text-v2-text-text-muted" role="status">
                <span class="size-2 shrink-0 rounded-full" classList={{ "bg-green-500": item().ok, "bg-v2-state-fg-danger": !item().ok }} />
                <span>{item().text}</span>
              </span>
            )}
          </Show>
        </div>
      </Card>
    </div>
  )
}

const rainbowTargets: { id: RainbowTarget; label: string }[] = [
  { id: "text", label: "Text" },
  { id: "background", label: "Background" },
]

// Only the rainbow theme reads this: the letters or the window change color, never the buttons and borders.
function RainbowSection() {
  const [target, setTarget] = createSignal<RainbowTarget>(getRainbow())
  const pick = (id: RainbowTarget) => {
    setRainbow(id)
    setTarget(id)
  }
  return (
    <div class="flex flex-col gap-3">
      <div class="flex gap-2 flex-wrap">
        <For each={rainbowTargets}>
          {(item) => (
            <button type="button" class={chip(target() === item.id)} onClick={() => pick(item.id)}>
              {item.label}
            </button>
          )}
        </For>
      </div>
      <p class="text-12-regular text-v2-text-text-faint">Text: the letters change color. Background: the window changes color.</p>
    </div>
  )
}

const fontRows = [
  { label: "Interface font", kind: "ui" as const },
  { label: "Code font", kind: "code" as const },
  { label: "Terminal font", kind: "terminal" as const },
]

function FontSection() {
  const appearance = createAppearanceSettingsController()
  const set = { ui: appearance.fonts.setUI, code: appearance.fonts.setCode, terminal: appearance.fonts.setTerminal }
  return (
    <div class="flex flex-col gap-4">
      <For each={fontRows}>
        {(row) => (
          <label class="flex flex-col gap-1.5">
            <span class="text-13-medium text-v2-text-text-base">{row.label}</span>
            <input
              type="text"
              class={field}
              style={{ "font-family": appearance.fonts[row.kind]().family }}
              placeholder={appearance.fonts[row.kind]().placeholder}
              value={appearance.fonts[row.kind]().value}
              spellcheck={false}
              autocomplete="off"
              onInput={(event) => set[row.kind](event.currentTarget.value)}
            />
          </label>
        )}
      </For>
    </div>
  )
}

function SizeSection() {
  const appearance = createAppearanceSettingsController()
  return (
    <Show when={appearance.zoom.available()}>
      <div class="flex gap-2 flex-wrap">
        <For each={appearance.zoom.options}>
          {(level) => (
            <button type="button" class={chip(appearance.zoom.current() === level)} onClick={() => appearance.zoom.select(level)}>
              {appearance.zoom.label(level)}
            </button>
          )}
        </For>
      </div>
    </Show>
  )
}

const motionOptions = [
  { value: "system", label: "System" },
  { value: "on", label: "Reduced" },
  { value: "off", label: "Full" },
] as const

function MotionSection() {
  const appearance = createAppearanceSettingsController()
  return (
    <div class="flex gap-2 flex-wrap">
      <For each={motionOptions}>
        {(item) => (
          <button type="button" class={chip(appearance.reduceMotion.current() === item.value)} onClick={() => appearance.reduceMotion.select(item.value)}>
            {item.label}
          </button>
        )}
      </For>
    </div>
  )
}

function ThemeSection() {
  const theme = useTheme()
  onMount(() => void theme.loadThemes())

  // Rainbow first, then the pastel themes; the rest keep their alphabetical order.
  const rank = (id: string) => (id === "rainbow" ? 2 : id.startsWith("pastel") ? 1 : 0)
  const ids = () => [...theme.ids()].sort((a, b) => rank(b) - rank(a))

  return (
    <section class="flex flex-col gap-5">
      <div class="flex flex-col gap-2">
        <h3 class="text-13-medium text-v2-text-text-base">Mode</h3>
        <div class="flex gap-2">
          <For each={schemes}>
            {(scheme) => (
              <button type="button" class={chip(theme.colorScheme() === scheme)} onClick={() => theme.setColorScheme(scheme)}>
                {scheme[0]!.toUpperCase() + scheme.slice(1)}
              </button>
            )}
          </For>
        </div>
      </div>
      <div class="flex flex-col gap-2">
        <h3 class="text-13-medium text-v2-text-text-base">Theme</h3>
        <div class="grid grid-cols-2 sm:grid-cols-3 gap-2.5">
          <For each={ids()}>
            {(id) => (
              <button type="button" class={`${chip(theme.themeId() === id)} truncate text-start`} onClick={() => theme.setTheme(id)}>
                {theme.name(id)}
              </button>
            )}
          </For>
        </div>
      </div>
    </section>
  )
}
