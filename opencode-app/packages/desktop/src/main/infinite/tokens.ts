import { loadRustAddon } from "./rust-addon"

export type TokenCounts = {
  input: number
  output: number
  reasoning: number
  cacheRead: number
  cacheWrite: number
  total: number
}

export type TokenStats = {
  allTime: TokenCounts
  ip: string
  ipTokens: TokenCounts
  ipCount: number
}

export type RawSessionTokens = {
  input?: unknown
  output?: unknown
  reasoning?: unknown
  cache?: { read?: unknown; write?: unknown }
  cacheRead?: unknown
  cacheWrite?: unknown
}

export type TokenTrackerOptions = {
  file: () => string
  dbFile?: () => string
  getKnownIp: () => string | undefined
  resolveIp?: () => Promise<string | undefined>
  saveDebounceMs?: number
}

const native = loadRustAddon<{
  emptyTokenCounts(): TokenCounts
  normalizeTokenCounts(raw?: RawSessionTokens | null): TokenCounts
  cloneTokenCounts(counts?: Partial<TokenCounts> | null): TokenCounts
  deltaTokenCounts(prev: TokenCounts | undefined, next: TokenCounts): TokenCounts
  parseSseUsage(block: string): { sessionID: string; tokens: TokenCounts } | undefined
  trackerCreate(): number
  trackerReconcile(id: number, storeFile: string, dbFile?: string): boolean
  trackerRecordUsage(
    id: number,
    storeFile: string,
    dbFile: string | undefined,
    sessionID: string,
    rawTokens: RawSessionTokens | TokenCounts,
    ip: string,
  ): { applied: boolean; dirty: boolean }
  trackerGetStats(id: number, storeFile: string, dbFile: string | undefined, ip: string): { stats: TokenStats; dirty: boolean }
  trackerFlush(id: number, storeFile: string): void
}>("tokens-rs")

export const emptyTokenCounts = () => native.emptyTokenCounts()
export const normalizeTokenCounts = (raw?: RawSessionTokens | null) => native.normalizeTokenCounts(raw)
export const cloneTokenCounts = (counts?: Partial<TokenCounts> | null) => native.cloneTokenCounts(counts)
export const deltaTokenCounts = (prev: TokenCounts | undefined, next: TokenCounts) => native.deltaTokenCounts(prev, next)
export const parseSseUsage = (block: string) => native.parseSseUsage(block)

export function createTokenTracker(opts: TokenTrackerOptions) {
  const id = native.trackerCreate()
  let saveTimer: ReturnType<typeof setTimeout> | undefined
  let writeChain = Promise.resolve()
  let opChain = Promise.resolve()

  const flush = async () => {
    if (saveTimer) {
      clearTimeout(saveTimer)
      saveTimer = undefined
    }
    const doFlush = () => native.trackerFlush(id, opts.file())
    writeChain = writeChain.then(doFlush, doFlush)
    await writeChain
  }

  const scheduleSave = () => {
    const delay = opts.saveDebounceMs ?? 250
    if (delay <= 0) {
      void flush()
      return
    }
    if (saveTimer) clearTimeout(saveTimer)
    saveTimer = setTimeout(() => {
      saveTimer = undefined
      const doFlush = () => native.trackerFlush(id, opts.file())
      writeChain = writeChain.then(doFlush, doFlush)
    }, delay)
    saveTimer.unref?.()
  }

  const resolveActiveIp = async (): Promise<string> => {
    const known = opts.getKnownIp()?.trim()
    if (known) return known
    if (opts.resolveIp) {
      const probed = (await opts.resolveIp().catch(() => ""))?.trim()
      if (probed) return probed
    }
    return "unknown"
  }

  const recordSessionUsage = (sessionID: string, rawTokens: RawSessionTokens | TokenCounts, explicitIp?: string) => {
    const task = opChain.then(async () => {
      const ip = explicitIp?.trim() || (await resolveActiveIp())
      const res = native.trackerRecordUsage(id, opts.file(), opts.dbFile?.(), sessionID, rawTokens, ip)
      if (res.dirty) scheduleSave()
      return res.applied
    })
    opChain = task.then(
      () => undefined,
      () => undefined,
    )
    return task
  }

  const handleSseBlock = async (block: string) => {
    const parsed = parseSseUsage(block)
    if (!parsed) return false
    return recordSessionUsage(parsed.sessionID, parsed.tokens)
  }

  const reconcile = () => {
    if (native.trackerReconcile(id, opts.file(), opts.dbFile?.())) scheduleSave()
  }

  const getStats = (): TokenStats => {
    const ip = opts.getKnownIp()?.trim() ?? ""
    if (!ip && opts.resolveIp) void opts.resolveIp().catch(() => undefined)
    const { stats, dirty } = native.trackerGetStats(id, opts.file(), opts.dbFile?.(), ip)
    if (dirty) scheduleSave()
    return stats
  }

  return {
    getStats,
    recordSessionUsage,
    handleSseBlock,
    reconcile,
    flush,
  }
}
