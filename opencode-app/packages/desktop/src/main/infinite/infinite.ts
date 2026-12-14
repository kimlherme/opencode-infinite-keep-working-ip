import { app } from "electron"
import { createServer as createHttpServer } from "node:http"
import { connect as tcp, createServer } from "node:net"
import os from "node:os"
import path from "node:path"
import { SidecarCredentials } from "../service/sidecar-credentials"
import { loadRustAddon, resolveNativeDir } from "./rust-addon"
import { createTokenTracker } from "./tokens"

if (!process.env.OPENCODE_USER_DATA && app?.getPath) process.env.OPENCODE_USER_DATA = app.getPath("userData")
if (!process.env.OPENCODE_APP_PATH && app?.getAppPath) process.env.OPENCODE_APP_PATH = app.getAppPath()
if (!process.env.OPENCODE_RESOURCES_PATH && process.resourcesPath) {
  process.env.OPENCODE_RESOURCES_PATH = process.resourcesPath
}
if (!process.env.OPENCODE_NATIVE_DIR) {
  const nativeDir = resolveNativeDir()
  if (nativeDir) process.env.OPENCODE_NATIVE_DIR = nativeDir
}

const nativeFetch = globalThis.fetch

export type Mode = "WARP" | "TOR" | "PROXY" | "SOCKS" | "MULLVAD" | "WINDSCRIBE" | "PSIPHON" | "LANTERN" | "URNETWORK" | "NONE"
// `busy` marks a refusal that is not a failure: another rotation already held the lock, so the caller
// should wait for it instead of counting the attempt against its own retry budget.
export type Result = { ok: boolean; message: string; ip?: string; busy?: boolean }
export type Options = {
  auto: boolean
  country: string
  custom: string
  fast: boolean
  attempts: number
  rotateUrl: string
  vpnLocations: string
  socks: string
  warpEngine: "auto" | "client" | "builtin"
  /** Opt-in WARP hardening for restrictive Wi-Fi networks. */
  warpStable?: boolean
  /** Retry IP rotation until a working exit answers. */
  rotateForever?: boolean
  /** Opt-in: resume a paused /goal only when it stopped from FreeUsageLimitError. */
  autoResumeGoal?: boolean
  burned: number
  /// The person picked Auto (engine-owned; setOptions leaves it alone).
  autoRoute?: boolean
}
export type AgentsMdPreset = { id: string; name: string; length: number }
export type AgentsMd = {
  enabled: boolean
  custom: boolean
  content: string
  default: string
  max: number
  maxPresets: number
  file: string
  active: string
  localFolder: string
  bundled: AgentsMdPreset[]
  presets: AgentsMdPreset[]
}

const native = loadRustAddon<{
  getOptions(): Options
  burnedExpired(burnedAt: number, now?: number): boolean
  clearBurned(): Promise<Result>
  parseSocks(token: string): { host: string; port: number; user?: string; pass?: string } | undefined
  fetchList(url: string): Promise<{ ok: boolean; text: string }>
  setOptions(next: Options): Promise<void>
  getMode(): Mode
  setMode(next: Mode): Promise<void>
  proxyEnv(): Record<string, string>
  serviceEnv(): Record<string, string>
  prepareMode(): Promise<void>
  rotate(m: Mode): Promise<Result>
  applyMode(next: Mode): Promise<Result>
  leaveMode(previous: Mode, next: Mode): Promise<void>
  shutdownChildren(): void
  checkIp(): Promise<Result>
  lock(by?: string, now?: number): number | undefined
  unlockEpoch(epoch: number): void
  forceUnlock(now?: number): string
  lockHolder(now?: number): string
  rotateOnly(): Promise<Result>
  probeIp(command: readonly string[], model?: string): Promise<"ok" | "limit" | "failed" | "retry">
  cleanupProbeSessions(): Promise<number>
  huntIp(command: readonly string[], forceProbe?: boolean, model?: string, timeStr?: string): Promise<Result>
  autoConnect(): Promise<Result & { mode?: Mode }>
  switchMode(next: Mode): Promise<Result & { superseded?: boolean }>
  cutToNone(): Promise<Result>
  routeInstalled(mode: "MULLVAD" | "WINDSCRIBE" | "PSIPHON" | "LANTERN"): Promise<boolean>
  setAutoRoute(on: boolean): unknown
  autoStatus(text: string, done?: boolean, timeStr?: string): void
  limitRetry(block: string): boolean
  limitSession(block: string): string | undefined
  isSessionBlocked(sessionID: string, fromStream: boolean, now?: number): boolean
  sessionModel(sessionID: string): Promise<string | undefined>
  findTrailingBarrenResumeId(msgs: unknown[]): string | undefined
  resumeSession(sessionID: string): Promise<boolean>
  decide(state: { now: number; last: number; streak: number; locked: boolean; pending: boolean }): {
    run: boolean
    pause?: boolean
    retryMs?: number
  }
  setSidecar(url?: string, password?: string): void
  knownIp(): string | undefined
  diagnosticsLogs?(): string
  cleanTrailingRetries(sessionID: string): Promise<boolean>
  agentsMdState(): AgentsMd
  agentsMdSetEnabled(enabled: boolean): AgentsMd
  agentsMdSetContent(content: string): AgentsMd
  agentsMdReset(): AgentsMd
  agentsMdSavePreset(name: string, content: string): AgentsMd
  agentsMdDeletePreset(id: string): AgentsMd
  agentsMdSelectPreset(id: string): AgentsMd
}>("infinite-rs")

const dataDir = () => path.join(process.env.XDG_DATA_HOME ?? path.join(os.homedir(), ".local", "share"), "opencode")

const tokenTracker = createTokenTracker({
  file: () => path.join(app.getPath("userData"), "infinite-tokens.json"),
  dbFile: () => path.join(dataDir(), "opencode.db"),
  getKnownIp: () => native.knownIp() ?? undefined,
  resolveIp: () => native.checkIp().then((res) => res.ip),
})

const syncSidecar = () => {
  const s = SidecarCredentials.get()
  native.setSidecar(s?.url, s?.password ?? undefined)
}
syncSidecar()
SidecarCredentials.onChange(syncSidecar)
app?.once?.("will-quit", () => {
  tokenTracker.flushSync()
  native.shutdownChildren()
})

export const getTokenStats = () => tokenTracker.getStats()

export const getOptions = () => native.getOptions()
export const burnedExpired = (burnedAt: number, now?: number) => native.burnedExpired(burnedAt, now)
export const clearBurned = () => native.clearBurned()
export const parseSocks = (token: string) => native.parseSocks(token)
export const fetchList = (url: string) => native.fetchList(url)
export const setOptions = (next: Options) => native.setOptions(next)
export const getMode = () => native.getMode()
// An addon built before this function existed lacks it; the copy still works without the logs.
export const diagnosticsLogs = () => {
  try {
    return native.diagnosticsLogs?.() ?? ""
  } catch {
    return ""
  }
}
export const setMode = (next: Mode) => native.setMode(next)
export const proxyEnv = () => native.proxyEnv()
export const serviceEnv = () => native.serviceEnv()
export const prepareMode = () => native.prepareMode()
export const rotate = (m: Mode) => native.rotate(m)
export const applyMode = (next: Mode) => native.applyMode(next)
export const leaveMode = (previous: Mode, next: Mode) => native.leaveMode(previous, next)
export const checkIp = () => native.checkIp()
export const forceUnlock = () => native.forceUnlock(Date.now())
export const lockHolder = () => native.lockHolder(Date.now())
export const rotateOnly = () => native.rotateOnly()
export const probeIp = (command: readonly string[], model?: string) => native.probeIp(command, model)
export const autoConnect = () => native.autoConnect()
export const switchMode = (next: Mode) => native.switchMode(next)
export const cutToNone = () => native.cutToNone()
export const routeInstalled = (mode: "MULLVAD" | "WINDSCRIBE" | "PSIPHON" | "LANTERN") => native.routeInstalled(mode)
export const setAutoRoute = (on: boolean) => native.setAutoRoute(on)
export const huntIp = (command: readonly string[], forceProbe?: boolean, model?: string) =>
  native.huntIp(command, forceProbe, model, new Date().toLocaleTimeString())
export const autoStatus = (text: string, done?: boolean) =>
  native.autoStatus(text, done, done ? new Date().toLocaleTimeString() : undefined)
export const limitRetry = (block: string) => native.limitRetry(block)
export const limitSession = (block: string) => native.limitSession(block)
export const sessionModel = (sessionID: string) => native.sessionModel(sessionID)
export const findTrailingBarrenResumeId = (msgs: unknown[]) => native.findTrailingBarrenResumeId(msgs)
export const resumeSession = (sessionID: string) => native.resumeSession(sessionID)
export const decide = (state: { now: number; last: number; streak: number; locked: boolean; pending: boolean }) =>
  native.decide(state)

export async function cleanupProbeSessions(): Promise<number> {
  const sidecar = SidecarCredentials.get()
  if (!sidecar) return 0
  if (globalThis.fetch === nativeFetch) return native.cleanupProbeSessions()

  const server = createHttpServer(async (req, res) => {
    try {
      const targetUrl = `${sidecar.url}${req.url ?? ""}`
      const hdrs: Record<string, string> = {}
      if (typeof req.headers.authorization === "string") hdrs.Authorization = req.headers.authorization
      const upstream = await globalThis.fetch(targetUrl, { method: req.method, headers: hdrs })
      const text = await upstream.text()
      res.writeHead(upstream.status, { "content-type": upstream.headers.get("content-type") ?? "application/json" })
      res.end(text)
    } catch {
      res.writeHead(502)
      res.end()
    }
  })
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", () => resolve()))
  const addr = server.address() as { port: number }
  native.setSidecar(`http://127.0.0.1:${addr.port}`, sidecar.password ?? undefined)
  try {
    return await native.cleanupProbeSessions()
  } finally {
    syncSidecar()
    server.close()
  }
}

export const pending = new Set<string>()

export function lock(by = "an action"): (() => void) | undefined {
  const epoch = native.lock(by, Date.now())
  if (epoch === undefined) return undefined
  let released = false
  return () => {
    if (released) return
    released = true
    native.unlockEpoch(epoch)
  }
}

function withProxyAuth(head: Buffer, url: URL) {
  if (!url.username) return head
  const text = head.toString("latin1")
  const end = text.indexOf("\r\n\r\n")
  if (end < 0) return head
  const login = Buffer.from(`${decodeURIComponent(url.username)}:${decodeURIComponent(url.password)}`).toString("base64")
  return Buffer.concat([
    Buffer.from(`${text.slice(0, end)}\r\nProxy-Authorization: Basic ${login}`, "latin1"),
    head.subarray(Buffer.byteLength(text.slice(0, end), "latin1")),
  ])
}

const gates = new Set<number>()
// Enough for any CONNECT head or handshake reply; a peer that sends more than this before ending
// its headers is not a client this gate can serve.
const MAX_GATE_HEAD = 64 * 1024
export function proxyGate(listen: number, target: () => string | undefined) {
  if (gates.has(listen)) return
  gates.add(listen)
  createServer((client) => {
    client.on("error", () => client.destroy())
    // The request is read until its headers end, not just the first segment: a CONNECT with long
    // headers (or a client that splits them) arrives in more than one chunk, and everything after
    // the first used to stay in the socket and get piped as tunnel payload once the proxy answered
    // — the proxy then read those bytes as the start of the stream and every request on it failed.
    let head = Buffer.alloc(0)
    const onHead = (chunk: Buffer) => {
      head = Buffer.concat([head, chunk])
      if (head.indexOf("\r\n\r\n") < 0) {
        if (head.length > MAX_GATE_HEAD) client.destroy()
        return
      }
      client.removeListener("data", onHead)
      client.pause()
      const until = Date.now() + 75_000
      const attempt = () => {
        if (client.destroyed) return
        const url = URL.parse(target() ?? "")
        if (!url?.port) return void (Date.now() < until ? setTimeout(attempt, 400) : client.destroy())
        const up = tcp(Number(url.port), url.hostname)
        let passed = false
        const retry = () => {
          if (passed) return
          passed = true
          up.destroy()
          if (Date.now() < until) setTimeout(attempt, 400)
          else client.destroy()
        }
        up.once("error", retry)
        up.once("close", retry)
        up.once("connect", () => {
          // `until` is only re-checked when an attempt fails, and a proxy that accepts the connection
          // and then says nothing has not failed yet: the client stayed paused on this socket for as
          // long as the upstream kept it open, with the 75 s budget never looked at again. The close
          // below is what schedules the next attempt.
          const stall = setTimeout(() => up.destroy(), Math.max(0, until - Date.now()))
          up.once("close", () => clearTimeout(stall))
          up.write(withProxyAuth(head, url))
          // The lookup gets the whole reply for the same reason, so a split status line is read
          // whole instead of being mistaken for a 2xx.
          let reply = Buffer.alloc(0)
          const onReply = (chunk: Buffer) => {
            reply = Buffer.concat([reply, chunk])
            if (reply.indexOf("\r\n\r\n") < 0 && reply.length <= MAX_GATE_HEAD) return
            // A proxy that answered holds the tunnel for as long as it likes: the stall timer only
            // covers the silence before the first byte.
            clearTimeout(stall)
            up.removeListener("data", onReply)
            if (/^HTTP\/1\.\d 5/.test(reply.toString("latin1", 0, 12))) return retry()
            passed = true
            up.removeListener("error", retry)
            up.removeListener("close", retry)
            up.on("error", () => client.destroy())
            up.pause()
            client.write(reply)
            client.pipe(up)
            up.pipe(client)
          }
          up.on("data", onReply)
        })
      }
      attempt()
    }
    client.on("data", onHead)
  })
    .on("error", () => undefined)
    .listen(listen, "127.0.0.1")
}

export const cleanTrailingRetries = (sessionID: string) => native.cleanTrailingRetries(sessionID)

export type WatchTrigger = ((why: string, sessionID?: string, fromStream?: boolean) => void) & {
  /** Drops a retry the watch queued, so Stop cannot be followed by a rotation it scheduled. */
  cancel: () => void
}

export function startWatch(rotateNow: (sessionID: string) => void, swapNow: () => void): WatchTrigger {
  let last = 0
  let streak = 0
  let fails = 0
  let swapped = 0
  let retry: ReturnType<typeof setTimeout> | undefined
  const swap = () => {
    if (!getOptions().auto || Boolean(lockHolder()) || Date.now() - swapped < 3_000) return
    swapped = Date.now()
    autoStatus("free limit reached, changing the IP while the chat waits…")
    swapNow()
  }
  const trigger = (why: string, sessionID = "", fromStream = false) => {
    const now = Date.now()
    if (sessionID && native.isSessionBlocked(sessionID, fromStream, now)) return
    if (!getOptions().auto) {
      // Nothing will resume a chat while auto-rotate is off, so a held id would only leak into the
      // next round and wake a chat that is not waiting.
      pending.clear()
      return
    }
    if (sessionID) pending.add(sessionID)
    if (now - last > 180_000) streak = 0
    const decision = decide({ now, last, streak, locked: Boolean(lockHolder()), pending: pending.size > 0 })
    // The queued retry carries the session through, so a chat that was waiting when the lock was
    // held is still guarded by `isSessionBlocked` when the retry fires.
    if (decision.retryMs !== undefined) {
      retry = setTimeout(() => {
        retry = undefined
        trigger(why, sessionID, fromStream)
      }, decision.retryMs)
      return
    }
    if (!decision.run) {
      if (decision.pause) autoStatus("auto-rotate paused: 10 rotations in a row, it tries again in 3 minutes")
      return
    }
    last = now
    streak++
    autoStatus(`${why}, changing the IP…`)
    rotateNow(sessionID)
  }
  // `checkIp` is two 20 s curls in the engine, so a tick can outlive the 15 s interval that started
  // it. Two overlapping ticks read the same failure twice, counted it as two and fired "connection
  // lost" after a single drop; and the second one could take the lock for a rotation the first was
  // already running. One tick at a time.
  let polling = false
  setInterval(async () => {
    if (polling) return
    polling = true
    try {
      const mode = getMode()
      const opts = getOptions()
      const ownList = (mode === "PROXY" && !!opts.custom) || mode === "SOCKS"
      if (mode === "NONE" || Boolean(lockHolder()) || (!opts.auto && !ownList)) return
      fails = (await checkIp()).ok ? 0 : fails + 1
      if (fails < 2) return
      fails = 0
      if (opts.auto) return trigger("connection lost")
      const release = lock()
      if (!release) return
      autoStatus("the proxy stopped answering, moving to the next one…")
      const result = await rotateOnly().finally(release)
      autoStatus(result.ok ? "moved to the next proxy" : result.message, true)
    } catch (error) {
      // The engine calls here reject when the native call fails (a missing or mismatched addon, a
      // poisoned lock, an engine Err). Without this the whole callback rejected every 15 s as an
      // unhandled rejection and the `fails` counter never moved, so the connection watchdog was dead
      // for the rest of the session — the one failure this loop exists to catch. A failing engine
      // call also says nothing about the connection, so `fails` is left as it was.
      console.error("[infinite] connection check failed:", error)
    } finally {
      polling = false
    }
  }, 15_000)
  void (async () => {
    // Its own backoff: the poll above owns `fails`, and the two loops are not measuring the same
    // thing. A stale sidecar password (401 after SidecarCredentials.onChange), a DNS failure and a
    // server that closes the stream all used to land in the same silent one-second retry, forever,
    // with nothing written down — the panel just stopped updating.
    let streamFails = 0
    let lastReason = ""
    for (;;) {
      try {
        const sidecar = SidecarCredentials.get()
        const url = sidecar && `${sidecar.url}/api/event`
        const auth = url && SidecarCredentials.authorization(sidecar, url)
        if (!url) {
          streamFails = 0
        } else {
          const res = await fetch(url, { headers: auth ? { Authorization: auth } : {} })
          if (!res.ok || !res.body) throw new Error(`${res.status} ${res.statusText}`.trim())
          streamFails = 0
          lastReason = ""
          tokenTracker.reconcile()
          const decoder = new TextDecoder()
          let buffer = ""
          for await (const chunk of res.body as unknown as AsyncIterable<Uint8Array>) {
            buffer += decoder.decode(chunk, { stream: true })
            const blocks = buffer.split("\n\n")
            buffer = blocks.pop() ?? ""
            for (const block of blocks) {
              if (limitRetry(block)) swap()
              const session = limitSession(block)
              if (session !== undefined) trigger("limit reached", session, true)
              void tokenTracker.handleSseBlock(block)
            }
          }
        }
      } catch (error) {
        const reason = error instanceof Error ? error.message : String(error)
        // Once per distinct reason, so a permanent failure does not fill the log at 1 Hz.
        if (reason !== lastReason) console.error("[infinite] the event stream stopped:", reason)
        lastReason = reason
        streamFails = Math.min(streamFails + 1, 5)
      }
      const wait = streamFails === 0 ? 1_000 : Math.min(1_000 * 2 ** streamFails, 30_000)
      await new Promise((r) => setTimeout(r, wait))
    }
  })()
  return Object.assign(trigger, {
    cancel: () => {
      if (retry) clearTimeout(retry)
      retry = undefined
    },
  })
}

export const agentsMdState = () => native.agentsMdState()
export const agentsMdSetEnabled = (enabled: boolean) => native.agentsMdSetEnabled(enabled)
export const agentsMdSetContent = (content: string) => native.agentsMdSetContent(content)
export const agentsMdReset = () => native.agentsMdReset()
export const agentsMdSavePreset = (name: string, content: string) => native.agentsMdSavePreset(name, content)
export const agentsMdDeletePreset = (id: string) => native.agentsMdDeletePreset(id)
export const agentsMdSelectPreset = (id: string) => native.agentsMdSelectPreset(id)
