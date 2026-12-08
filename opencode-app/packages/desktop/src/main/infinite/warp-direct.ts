import { app } from "electron"
import { connect as tcp } from "node:net"
import { loadRustAddon } from "./rust-addon"

if (!process.env.OPENCODE_APP_PATH && app?.getAppPath) process.env.OPENCODE_APP_PATH = app.getAppPath()
if (!process.env.OPENCODE_RESOURCES_PATH && process.resourcesPath) {
  process.env.OPENCODE_RESOURCES_PATH = process.resourcesPath
}

export interface Profile {
  readonly privateKey: string
  readonly address: string
  readonly address6?: string
  readonly peerKey: string
  readonly endpoint: string
}

const native = loadRustAddon<{
  tunnelPath(): string
  available(): boolean
  portOf(value: number): number
  register(): Promise<Profile>
  config(profile: Profile, port: number): string
  forget(): void
  profile(): Profile | undefined
  stop(): Promise<void>
  start(port: number): Promise<Profile>
  rotate(port: number): Promise<Profile>
}>("warp-direct-rs")

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms))

export const tunnelPath = () => native.tunnelPath()
export const available = () => native.available()
export const portOf = (value: number) => native.portOf(value)
export const register = () => native.register()
export const config = (prof: Profile, port: number) => native.config(prof, port)
export const forget = () => native.forget()
export const profile = () => native.profile()
export const stop = () => native.stop()
export const start = (port: number) => native.start(port)
export const rotate = (port: number) => native.rotate(port)

function ready(port: number, timeoutMs = 500): Promise<boolean> {
  return new Promise((resolve) => {
    const socket = tcp({ host: "127.0.0.1", port })
    let settled = false
    const done = (ok: boolean) => {
      if (settled) return
      settled = true
      socket.destroy()
      resolve(ok)
    }
    socket.setTimeout(timeoutMs, () => done(false))
    socket.once("connect", () =>
      socket.write("CONNECT www.cloudflare.com:443 HTTP/1.1\r\nHost: www.cloudflare.com:443\r\n\r\n"),
    )
    socket.once("data", (chunk) => done(/^HTTP\/1\.[01] 200/.test(String(chunk))))
    socket.once("error", () => done(false))
    socket.once("close", () => done(false))
  })
}

export async function waitReady(port: number, alive: () => boolean, timeoutMs = 25_000) {
  const deadline = Date.now() + timeoutMs
  while (Date.now() < deadline) {
    if (!alive()) throw new Error("The WARP tunnel stopped as soon as it started.")
    const left = deadline - Date.now()
    if (await ready(port, Math.min(2_000, Math.max(250, left)))) return true
    await sleep(100)
  }
  return false
}
