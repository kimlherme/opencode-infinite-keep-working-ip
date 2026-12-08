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
export type Result = { ok: boolean; message: string; ip?: string }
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
  void tokenTracker.flush()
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
export function proxyGate(listen: number, target: () => string | undefined) {
  if (gates.has(listen)) return
  gates.add(listen)
  createServer((client) => {
    client.on("error", () => client.destroy())
    client.once("data", (head) => {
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
          up.write(withProxyAuth(head, url))
          up.once("data", (reply) => {
            if (/^HTTP\/1\.\d 5/.test(reply.toString("latin1", 0, 12))) return retry()
            passed = true
            up.removeListener("error", retry)
            up.removeListener("close", retry)
            up.on("error", () => client.destroy())
            client.write(reply)
            client.pipe(up)
            up.pipe(client)
          })
        })
      }
      attempt()
    })
  })
    .on("error", () => undefined)
    .listen(listen, "127.0.0.1")
}

export const cleanTrailingRetries = (sessionID: string) => native.cleanTrailingRetries(sessionID)

export function startWatch(rotateNow: (sessionID: string) => void, swapNow: () => void) {
  let last = 0
  let streak = 0
  let fails = 0
  let swapped = 0
  const swap = () => {
    if (!getOptions().auto || Boolean(lockHolder()) || Date.now() - swapped < 3_000) return
    swapped = Date.now()
    autoStatus("free limit reached, changing the IP while the chat waits…")
    swapNow()
  }
  const trigger = (why: string, sessionID = "", fromStream = false) => {
    const now = Date.now()
    if (sessionID && native.isSessionBlocked(sessionID, fromStream, now)) return
    if (!getOptions().auto) return
    if (sessionID) pending.add(sessionID)
    if (now - last > 180_000) streak = 0
    const decision = decide({ now, last, streak, locked: Boolean(lockHolder()), pending: pending.size > 0 })
    if (decision.retryMs !== undefined) return void setTimeout(() => trigger(why), decision.retryMs)
    if (!decision.run) {
      if (decision.pause) autoStatus("auto-rotate paused: 10 rotations in a row, it tries again in 3 minutes")
      return
    }
    last = now
    streak++
    autoStatus(`${why}, changing the IP…`)
    rotateNow(sessionID)
  }
  setInterval(async () => {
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
  }, 15_000)
  void (async () => {
    for (;;) {
      try {
        const sidecar = SidecarCredentials.get()
        const url = sidecar && `${sidecar.url}/api/event`
        const auth = url && SidecarCredentials.authorization(sidecar, url)
        if (url) {
          const res = await fetch(url, { headers: auth ? { Authorization: auth } : {} })
          if (res.body) {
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
        }
      } catch {}
      await new Promise((r) => setTimeout(r, 1000))
    }
  })()
  return trigger
}

export const agentsMdState = () => native.agentsMdState()
export const agentsMdSetEnabled = (enabled: boolean) => native.agentsMdSetEnabled(enabled)
export const agentsMdSetContent = (content: string) => native.agentsMdSetContent(content)
export const agentsMdReset = () => native.agentsMdReset()
export const agentsMdSavePreset = (name: string, content: string) => native.agentsMdSavePreset(name, content)
export const agentsMdDeletePreset = (id: string) => native.agentsMdDeletePreset(id)
export const agentsMdSelectPreset = (id: string) => native.agentsMdSelectPreset(id)
