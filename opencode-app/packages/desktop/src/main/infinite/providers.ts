import { app } from "electron"
import { execFile } from "node:child_process"
import { createHash, randomBytes } from "node:crypto"
import { createServer } from "node:http"
import { chmod, copyFile, mkdir, readdir, readFile, unlink, writeFile } from "node:fs/promises"
import os from "node:os"
import path from "node:path"
import { loadRustAddon } from "./rust-addon"

import { readFileSync } from "node:fs"

if (!process.env.OPENCODE_APP_PATH && app?.getAppPath) process.env.OPENCODE_APP_PATH = app.getAppPath()
if (!process.env.OPENCODE_RESOURCES_PATH && process.resourcesPath) {
  process.env.OPENCODE_RESOURCES_PATH = process.resourcesPath
}

export type Setup = {
  readonly deepaiKey: string
  readonly omnirouteUrl: string
  readonly omnirouteKey: string
}

const native = loadRustAddon<{
  ensureProviders(): Promise<{ file: string; added: string[] }>
  providerStatus(): Promise<{
    deepai: boolean
    deepaiKey: boolean
    omniroute: boolean
    omnirouteKey: boolean
    omnirouteUrl: string
  }>
}>("providers-rs")

export const ensureProviders = () => {
  try {
    const file = path.join(app.getAppPath(), "resources", "provider-profile.json")
    process.env.OPENCODE_PROVIDER_PROFILE_JSON = readFileSync(file, "utf8")
  } catch {
    delete process.env.OPENCODE_PROVIDER_PROFILE_JSON
  }
  return native.ensureProviders()
}
export const providerStatus = () => native.providerStatus()

type Provider = Record<string, unknown>
type Config = { providers?: Record<string, Provider>; provider?: Record<string, Provider>; [key: string]: unknown }
type Profile = { provider: { deepai?: Provider; omniroute?: Provider } }

const DEEPAI_MODEL_BASE = "https://api.deepai.org/deepai_code"
const LOGIN_TIMEOUT_MS = 5 * 60_000
const configDir = () => path.join(process.env.XDG_CONFIG_HOME ?? path.join(os.homedir(), ".config"), "opencode")
const record = (v: unknown) => (v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : {})
const normalizeUrl = (v: string) => {
  const t = v.trim().replace(/\/+$/, "")
  return /^https?:\/\/[^\s/]+/i.test(t) ? t : ""
}
const loginPage = (title: string, message: string) =>
  `<!doctype html><html><head><meta charset="utf-8"><title>${title}</title></head><body style="font-family:system-ui,sans-serif;max-width:520px;margin:12vh auto;padding:0 24px;color:#171717"><h1 style="font-size:22px">${title}</h1><p style="font-size:15px;line-height:1.5">${message}</p></body></html>`

async function configPath() {
  const dir = configDir()
  for (const name of ["opencode.json", "opencode.jsonc"]) {
    const file = path.join(dir, name)
    if (await readFile(file).then(() => true, () => false)) return file
  }
  return path.join(dir, "opencode.json")
}

async function restrict(file: string) {
  if (process.platform === "win32") {
    await new Promise<void>((resolve) =>
      execFile("icacls", [file, "/inheritance:r", "/grant:r", `${os.userInfo().username}:F`], { timeout: 5_000, windowsHide: true }, () => resolve()),
    )
    return
  }
  await chmod(file, 0o600)
}

export async function saveProviders(input: Setup, options: { refreshOmni?: boolean } = {}) {
  await ensureProviders()
  const file = await configPath()
  const config = JSON.parse((await readFile(file, "utf8").catch(() => "")) || "{}") as Config
  const profile = JSON.parse(await readFile(path.join(app.getAppPath(), "resources", "provider-profile.json"), "utf8")) as Profile
  const providers = (config.providers ?? {}) as Record<string, Provider>
  const deepaiKey = input.deepaiKey.trim()
  const omnirouteKey = input.omnirouteKey.trim()
  const omnirouteUrl = normalizeUrl(input.omnirouteUrl) || (await providerStatus()).omnirouteUrl

  const existingDeep = record(providers.deepai)
  const deepai: Provider = { ...structuredClone(record(profile.provider.deepai)), ...existingDeep }
  const deepSettings = { ...record(record(profile.provider.deepai).settings), ...record(existingDeep.settings) }
  if (deepaiKey) deepSettings.apiKey = deepaiKey
  const headers = { ...record(record(profile.provider.deepai).headers), ...record(existingDeep.headers) }
  const laneNum = Number(typeof headers["X-DeepAI-Code-Theos"] === "string" ? headers["X-DeepAI-Code-Theos"].trim() : "")
  if (!Number.isFinite(laneNum) || laneNum < 8) headers["X-DeepAI-Code-Theos"] = "8"
  if (typeof deepSettings.apiKey === "string" && deepSettings.apiKey) {
    headers["api-key"] = deepSettings.apiKey
    const listed = record(deepai.models)
    const profModels = record(record(profile.provider.deepai).models)
    if (Object.keys(listed).length === 0 && Object.keys(profModels).length > 0) deepai.models = structuredClone(profModels)
  }
  if (!headers["X-DeepAI-Code-Instance"]) headers["X-DeepAI-Code-Instance"] = randomBytes(16).toString("hex")
  if (!headers["X-DeepAI-Code-Machine"] && process.env.OPENCODE_DEEPAI_MACHINE)
    headers["X-DeepAI-Code-Machine"] = createHash("sha256").update(process.env.OPENCODE_DEEPAI_MACHINE).digest("hex")
  deepai.settings = deepSettings
  deepai.headers = headers
  providers.deepai = deepai

  const existingOmni = record(providers.omniroute)
  const omniroute: Provider = { ...structuredClone(record(profile.provider.omniroute)), ...existingOmni }
  const omniSettings = { ...record(record(profile.provider.omniroute).settings), ...record(existingOmni.settings) }
  const targetUrl = omnirouteUrl || (typeof omniSettings.baseURL === "string" ? omniSettings.baseURL : "")
  const targetKey = omnirouteKey || (typeof omniSettings.apiKey === "string" ? omniSettings.apiKey : "")
  let modelNote = ""
  if (targetUrl && options.refreshOmni !== false) {
    const candidates = /\/v1\/?$/i.test(targetUrl) ? [targetUrl] : [targetUrl, `${targetUrl}/v1`]
    let loaded = false
    for (const candidate of candidates) {
      const res = await fetch(`${candidate}/models`, {
        headers: { accept: "application/json", ...(targetKey ? { authorization: `Bearer ${targetKey}` } : {}) },
        signal: AbortSignal.timeout(20_000),
      }).catch(() => undefined)
      if (!res?.ok) continue
      const body = (await res.json().catch(() => ({}))) as { data?: unknown[] }
      const models: Record<string, Provider> = {}
      for (const item of Array.isArray(body.data) ? body.data : []) {
        const entry = record(item)
        const id = typeof entry.id === "string" ? entry.id.trim() : ""
        if (!id || /\s/.test(id)) continue
        const ctx = Number(entry.context_length ?? entry.context_window ?? record(entry.limit).context)
        models[id] = {
          name: id,
          limit: { context: Number.isFinite(ctx) && ctx > 0 ? Math.round(ctx) : 128_000, output: 16_384 },
          capabilities: { tools: true, input: ["text"], output: ["text"], temperature: true },
          variants: [],
        }
      }
      if (Object.keys(models).length) {
        omniSettings.baseURL = candidate
        omniroute.models = models
        modelNote = ` ${Object.keys(models).length} models read from ${candidate}.`
        loaded = true
        break
      }
    }
    if (!loaded) {
      omniSettings.baseURL = targetUrl
      modelNote = " The model list could not be read; keeping the shipped list."
    }
  } else if (targetUrl) omniSettings.baseURL = targetUrl
  if (targetKey) omniSettings.apiKey = targetKey
  omniroute.settings = omniSettings
  providers.omniroute = omniroute

  config.providers = providers
  delete config.provider
  await mkdir(path.dirname(file), { recursive: true })
  if (await readFile(file).then(() => true, () => false)) {
    const backup = `${file}.bak-infinite-providers-${new Date().toISOString().replace(/[:.]/g, "-")}`
    await copyFile(file, backup)
    await restrict(backup)
    const dir = path.dirname(file)
    const prefix = `${path.basename(file)}.bak-infinite-providers-`
    const old = (await readdir(dir).catch(() => [] as string[])).filter((e) => e.startsWith(prefix)).sort()
    for (const stale of old.slice(0, Math.max(0, old.length - 3))) await unlink(path.join(dir, stale)).catch(() => {})
  }
  await writeFile(file, `${JSON.stringify(config, null, 2)}\n`, { encoding: "utf8", mode: 0o600 })
  await restrict(file)
  return {
    ok: true,
    message: `Providers saved in ${file}. DeepAI: ${providers.deepai ? "listed" : "missing"}; OmniRoute: ${providers.omniroute ? "listed" : "missing"}.${modelNote}`,
  }
}

export async function deepaiLogin(openExternal?: (url: string) => Promise<void>): Promise<{ ok: boolean; message: string }> {
  const open =
    openExternal ??
    (async (url: string) => {
      const { shell } = await import("electron")
      await shell.openExternal(url)
    })
  const state = randomBytes(32).toString("hex")
  const code = await new Promise<string>((resolve, reject) => {
    let settled = false
    const server = createServer((request, response) => {
      const url = new URL(request.url ?? "/", "http://127.0.0.1")
      if (request.method !== "GET" || url.pathname !== "/auth-callback") return void response.writeHead(404).end()
      const value = url.searchParams.get("code")
      const failure =
        url.searchParams.get("state") !== state
          ? "Invalid sign-in state. Start the DeepAI login again."
          : !value
            ? "DeepAI did not return a code. Start the login again."
            : undefined
      response.writeHead(failure ? 400 : 200, { "Content-Type": "text/html; charset=utf-8" })
      response.end(failure ? loginPage("DeepAI sign-in failed", failure) : loginPage("DeepAI connected", "You can close this window and return to OpenCode."))
      finish(failure ? new Error(failure) : undefined, value ?? undefined)
    })
    const timer = setTimeout(() => finish(new Error("DeepAI sign-in timed out. Start it again.")), LOGIN_TIMEOUT_MS)
    function finish(error?: Error, value?: string) {
      if (settled) return
      settled = true
      clearTimeout(timer)
      server.close()
      if (error) reject(error)
      else resolve(value ?? "")
    }
    server.once("error", (error) => finish(error))
    server.listen(0, "127.0.0.1", () => {
      const address = server.address()
      if (!address || typeof address === "string") return finish(new Error("Could not open the DeepAI sign-in port."))
      const url = `${DEEPAI_MODEL_BASE}/desktop_auth/?${new URLSearchParams({ state, port: String(address.port) })}`
      void open(url).catch((error) => finish(error instanceof Error ? error : new Error(String(error))))
    })
  })
  try {
    const response = await fetch(`${DEEPAI_MODEL_BASE}/desktop_auth/exchange/`, {
      method: "POST",
      headers: { accept: "application/json", "content-type": "application/json" },
      body: JSON.stringify({ code }),
      signal: AbortSignal.timeout(30_000),
    })
    if (response.status === 400 || response.status === 401)
      return { ok: false, message: "That DeepAI sign-in link expired or was already used. Start the login again." }
    if (!response.ok) return { ok: false, message: `DeepAI sign-in failed (${response.status}).` }
    const body = (await response.json().catch(() => undefined)) as { api_key?: unknown; username?: unknown } | undefined
    if (!body || typeof body.api_key !== "string" || !body.api_key.trim())
      return { ok: false, message: "DeepAI did not return an account key." }
    const saved = await saveProviders({ deepaiKey: body.api_key, omnirouteUrl: "", omnirouteKey: "" }, { refreshOmni: false })
    const username = typeof body.username === "string" && body.username ? ` (${body.username})` : ""
    return { ok: saved.ok, message: saved.ok ? `DeepAI connected${username}.` : saved.message }
  } catch (error) {
    return { ok: false, message: `DeepAI sign-in exchange failed: ${error instanceof Error ? error.message : String(error)}` }
  }
}
