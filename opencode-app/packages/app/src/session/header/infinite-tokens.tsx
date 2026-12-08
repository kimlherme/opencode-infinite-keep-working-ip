import { Show, createEffect, createMemo, createSignal, onCleanup, type JSX } from "solid-js"
import { Button } from "@opencode/ui/button"
import { Menu } from "@opencode/ui/menu"
import { Tooltip } from "@opencode/ui/tooltip"
import { useLanguage } from "@/runtime/i18n/language"
import { usePlatform } from "@/runtime/platform/platform"

type TokenCounts = {
  input: number
  output: number
  reasoning: number
  cacheRead: number
  cacheWrite: number
  total: number
}

type TokenStats = {
  allTime: TokenCounts
  ip: string
  ipTokens: TokenCounts
  ipCount: number
}

const EMPTY_COUNTS: TokenCounts = {
  input: 0,
  output: 0,
  reasoning: 0,
  cacheRead: 0,
  cacheWrite: 0,
  total: 0,
}

const EMPTY_STATS: TokenStats = {
  allTime: EMPTY_COUNTS,
  ip: "",
  ipTokens: EMPTY_COUNTS,
  ipCount: 0,
}

const POLL_MS = 3_000

/** Renders persistent all-time and per-IP token totals cleanly inside the session header beside the context usage ring. */
export function SessionInfiniteTokens(props: {
  compact?: boolean
  active?: boolean
  /** Reactive signal bumped when messages/usage change so the readout refreshes promptly without waiting for the poll interval. */
  signal?: number
}) {
  const platform = usePlatform()
  const language = useLanguage()
  const getStats = () => platform.infinite?.getTokenStats
  const [stats, setStats] = createSignal<TokenStats>(EMPTY_STATS)
  let inFlight = false

  const refresh = async () => {
    const fn = getStats()
    if (!fn || inFlight) return
    inFlight = true
    try {
      const next = await fn()
      if (next) setStats(next)
    } catch {
      // Ignore transient startup IPC timing while the main process finishes initializing.
    } finally {
      inFlight = false
    }
  }

  createEffect(() => {
    const fn = getStats()
    if (!fn) return
    const active = props.active !== false
    void props.signal
    void refresh()
    const onConnection = () => void refresh()
    window.addEventListener("infinite-connection", onConnection)
    const timer = active ? setInterval(() => void refresh(), POLL_MS) : undefined
    onCleanup(() => {
      if (timer) clearInterval(timer)
      window.removeEventListener("infinite-connection", onConnection)
    })
  })

  const compact = (value: number) =>
    new Intl.NumberFormat(language.locale(), {
      notation: "compact",
      maximumFractionDigits: value >= 1_000 ? 1 : 0,
    })
      .format(value)
      .toLocaleLowerCase(language.locale())

  const exact = (value: number) => value.toLocaleString(language.locale())

  const tooltipText = createMemo(() => {
    const current = stats()
    const ipLabel = current.ip ? `IP (${current.ip})` : "IP"
    return `Total: ${exact(current.allTime.total)} · ${ipLabel}: ${exact(current.ipTokens.total)}`
  })

  const row = (label: JSX.Element, value: JSX.Element) => (
    <div class="flex h-6 min-w-0 items-center gap-4 px-3 text-[12px] font-[440] leading-[var(--line-height-compact)] tracking-[-0.04px]">
      <span class="shrink-0 text-v2-text-text-muted">{label}</span>
      <span class="ml-auto min-w-0 truncate text-right tabular-nums text-v2-text-text-base">{value}</span>
    </div>
  )

  const headerRow = (title: string, total: number) => (
    <div class="flex h-7 min-w-0 items-center gap-3 px-3 text-[12px] font-[550] leading-[var(--line-height-compact)]">
      <span class="truncate text-v2-text-text-base">{title}</span>
      <span class="ml-auto shrink-0 tabular-nums text-v2-text-text-base">{exact(total)}</span>
    </div>
  )

  return (
    <Show when={getStats()}>
      <Menu
        placement="bottom-end"
        gutter={4}
        modal={false}
        onOpenChange={(open) => {
          if (open) void refresh()
        }}
      >
        <Tooltip value={tooltipText()} placement="bottom">
          <Menu.Trigger
            as={Button}
            type="button"
            variant="ghost-muted"
            class="group shrink-0"
            data-slot="session-infinite-tokens"
            style={{ padding: "0 6px", color: "var(--v2-text-text-faint)" }}
            aria-label={tooltipText()}
          >
            <span class="flex items-center gap-1.5 whitespace-nowrap tabular-nums group-active:text-v2-text-text-muted">
              <Show when={!props.compact} fallback={<span>{`${compact(stats().allTime.total)} · ${compact(stats().ipTokens.total)}`}</span>}>
                <span>{`Total ${compact(stats().allTime.total)}`}</span>
                <span aria-hidden="true" class="flex w-1 shrink-0 items-center justify-center opacity-70">
                  ·
                </span>
                <span>{`IP ${compact(stats().ipTokens.total)}`}</span>
              </Show>
            </span>
          </Menu.Trigger>
        </Tooltip>
        <Menu.Portal>
          <Menu.Content class="w-[248px] max-w-[calc(100vw-16px)] py-1" aria-label="Token usage breakdown">
            {headerRow("Total (All-time)", stats().allTime.total)}
            {row("Input", exact(stats().allTime.input))}
            {row("Output", exact(stats().allTime.output))}
            {row("Reasoning", exact(stats().allTime.reasoning))}
            {row("Cache read", exact(stats().allTime.cacheRead))}
            <Menu.Separator />
            {headerRow(stats().ip ? `IP (${stats().ip})` : "Current IP", stats().ipTokens.total)}
            {row("Input", exact(stats().ipTokens.input))}
            {row("Output", exact(stats().ipTokens.output))}
            {row("Reasoning", exact(stats().ipTokens.reasoning))}
            {row("Cache read", exact(stats().ipTokens.cacheRead))}
            {row("Tracked IPs", exact(stats().ipCount))}
          </Menu.Content>
        </Menu.Portal>
      </Menu>
    </Show>
  )
}
