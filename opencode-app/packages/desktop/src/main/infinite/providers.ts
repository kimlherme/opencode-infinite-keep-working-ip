import { app } from "electron"
import { execFile } from "node:child_process"
import { createHash, randomBytes } from "node:crypto"
import { createServer } from "node:http"
import { chmod, copyFile, mkdir, readdir, readFile, unlink, writeFile } from "node:fs/promises"
import os from "node:os"
import path from "node:path"
import { type ParseError, applyEdits, modify, parse, printParseErrorCode } from "jsonc-parser"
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

// Reads the file that holds the person's OpenCode config. A file that cannot be read is not an
// empty one: treating the two the same rewrites it with only `providers` and drops every other
// key it held (model, theme, permissions, MCP servers), with no backup to put back.
async function readConfig(file: string): Promise<{ ok: true; text: string; exists: boolean } | { ok: false; message: string }> {
  try {
    return { ok: true, text: await readFile(file, "utf8"), exists: true }
  } catch (error) {
    // SAFETY: a caught value is whatever was thrown; the two fields read here are optional on Error
    // and ErrnoException, so an unexpected throw leaves them undefined instead of failing.
    const thrown = error as Error & NodeJS.ErrnoException
    if (thrown.code === "ENOENT") return { ok: true, text: "", exists: false }
    return { ok: false, message: `${file} could not be read (${thrown.message ?? thrown}), so the providers were not saved.` }
  }
}

// `configPath()` prefers `opencode.jsonc`, and that file exists precisely to hold comments and
// trailing commas: the server reads it that way. Refusing to parse it left the person who keeps one
// unable to save their providers at all, with nothing to do but hand-edit the file.
function parseConfig(file: string, text: string): { ok: true; config: Config } | { ok: false; message: string } {
  if (!text.trim()) return { ok: true, config: {} }
  const errors: ParseError[] = []
  const parsed = parse(text, errors, { allowTrailingComma: true })
  if (errors.length) {
    const first = errors[0]
    return {
      ok: false,
      message: `${file} could not be parsed (${printParseErrorCode(first.error)} at offset ${first.offset}); the providers were not saved.`,
    }
  }
  // SAFETY: a parsed document is JSON's value kinds; Config is the shape this file is written with,
  // and every reader below tolerates a missing key.
  return { ok: true, config: parsed && typeof parsed === "object" && !Array.isArray(parsed) ? (parsed as Config) : {} }
}

// Rewriting the whole document as JSON dropped every comment in an `opencode.jsonc`, which is the
// one thing that file is for. Editing the text in place touches only the keys this function owns.
function writeConfig(text: string, config: Config) {
  const formatting = { formattingOptions: { insertSpaces: true, tabSize: 2, eol: "\n" } }
  let next = text.trim() ? text : "{}\n"
  next = applyEdits(next, modify(next, ["providers"], config.providers, formatting))
  // The old singular key is gone from the schema; a config that still has it would keep confusing
  // the next reader.
  next = applyEdits(next, modify(next, ["provider"], undefined, formatting))
  return next.endsWith("\n") ? next : `${next}\n`
}

async function restrict(file: string) {
  if (process.platform === "win32") {
    // A discarded error left the key file with inherited permissions while the save reported
    // success. Reject instead, so the caller can say the keys are not restricted.
    await new Promise<void>((resolve, reject) =>
      execFile(
        "icacls",
        [file, "/inheritance:r", "/grant:r", `${os.userInfo().username}:F`],
        { timeout: 5_000, windowsHide: true },
        (error, _stdout, stderr) => (error ? reject(new Error(stderr.trim() || error.message)) : resolve()),
      ),
    )
    return
  }
  await chmod(file, 0o600)
}

export async function saveProviders(input: Setup, options: { refreshOmni?: boolean } = {}) {
  await ensureProviders()
  const file = await configPath()
  const existing = await readConfig(file)
  if (!existing.ok) return { ok: false, message: existing.message }
  const parsed = parseConfig(file, existing.text)
  if (!parsed.ok) return { ok: false, message: parsed.message }
  const config = parsed.config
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
  await mkdir(path.dirname(file), { recursive: true })
  if (existing.exists) {
    const backup = `${file}.bak-infinite-providers-${new Date().toISOString().replace(/[:.]/g, "-")}`
    await copyFile(file, backup)
    await restrict(backup).catch((error: unknown) => {
      console.warn("[infinite] backup permissions could not be restricted:", error)
    })
    const dir = path.dirname(file)
    const prefix = `${path.basename(file)}.bak-infinite-providers-`
    const old = (await readdir(dir).catch(() => [] as string[])).filter((e) => e.startsWith(prefix)).sort()
    for (const stale of old.slice(0, Math.max(0, old.length - 3))) await unlink(path.join(dir, stale)).catch(() => {})
  }
  await writeFile(file, writeConfig(existing.text, config), { encoding: "utf8", mode: 0o600 })
  try {
    await restrict(file)
  } catch (error) {
    // The keys are written, so this cannot pretend nothing happened: say the save landed and that
    // the file is still readable by other accounts on the machine.
    return {
      ok: false,
      message: `Providers saved in ${file}, but its permissions could not be restricted (${error instanceof Error ? error.message : String(error)}). The API keys are readable by other accounts on this machine.`,
    }
  }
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
