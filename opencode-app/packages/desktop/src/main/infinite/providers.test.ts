import { expect, mock, test } from "bun:test"
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs"
import { createServer } from "node:http"
import os from "node:os"
import path from "node:path"

const root = mkdtempSync(path.join(os.tmpdir(), "oc-providers-"))
mkdirSync(path.join(root, "resources"), { recursive: true })
mkdirSync(path.join(root, "config", "opencode"), { recursive: true })
writeFileSync(
  path.join(root, "resources", "provider-profile.json"),
  JSON.stringify({
    provider: {
      deepai: {
        name: "DeepAI",
        settings: { baseURL: "https://api.deepai.org/deepai_code" },
        headers: { "X-DeepAI-Code-Theos": "8" },
        models: { one: { name: "One" } },
      },
      omniroute: { name: "OmniRoute", settings: { baseURL: "https://old.example/v1" }, models: { two: { name: "Two" } } },
    },
  }),
)
process.env.XDG_CONFIG_HOME = path.join(root, "config")
process.env.OPENCODE_DEEPAI_MACHINE = "test-machine"
const electron = {
  app: { getAppPath: () => root, getPath: () => root, once: () => undefined },
  shell: { openExternal: async () => undefined },
}
mock.module("electron", () => ({ ...electron, default: electron }))
const { deepaiLogin, ensureProviders, providerStatus, saveProviders } = await import("./providers")

const file = path.join(root, "config", "opencode", "opencode.json")
const read = () => JSON.parse(readFileSync(file, "utf8"))

test("startup installs both provider definitions without keys or a singular provider key", async () => {
  const result = await ensureProviders()
  expect(result.added).toEqual(["deepai", "omniroute"])
  const config = read()
  expect(config.provider).toBeUndefined()
  expect(config.providers.deepai.settings.apiKey).toBeUndefined()
  expect(config.providers.deepai.headers["api-key"]).toBeUndefined()
  expect(config.providers.deepai.headers["X-DeepAI-Code-Machine"]).toMatch(/^[0-9a-f]{64}$/)
  expect(config.providers.omniroute.name).toBe("OmniRoute")
  expect(config.providers.deepai.models).toEqual({})
  expect(config.providers.omniroute.models).toEqual({})
  expect(await providerStatus()).toEqual({
    deepai: true,
    deepaiKey: false,
    omniroute: true,
    omnirouteKey: false,
    omnirouteUrl: "https://old.example/v1",
  })
})

test("a second startup leaves the user's provider settings alone", async () => {
  const before = read()
  const result = await ensureProviders()
  expect(result.added).toEqual([])
  expect(read()).toEqual(before)
})

test("startup clears a shipped catalog from a provider that still has no key", async () => {
  writeFileSync(
    file,
    JSON.stringify(
      {
        providers: {
          deepai: {
            name: "DeepAI",
            settings: { baseURL: "https://api.deepai.org/deepai_code" },
            models: { one: { name: "One" } },
          },
          omniroute: {
            name: "OmniRoute",
            settings: { baseURL: "https://old.example/v1" },
            models: { two: { name: "Two" } },
          },
        },
      },
      null,
      2,
    ),
    "utf8",
  )
  expect((await ensureProviders()).added).toEqual([])
  const config = read()
  expect(config.providers.deepai.models).toEqual({})
  expect(config.providers.omniroute.models).toEqual({})
  expect(config.providers.omniroute.settings.baseURL).toBe("https://old.example/v1")
})

test("saving adds the keys and restores DeepAI's catalog; OmniRoute waits for a live list", async () => {
  const saved = await saveProviders({
    deepaiKey: "deepai-key",
    omnirouteUrl: "https://gateway.example/v1/",
    omnirouteKey: "omni-key",
  }, { refreshOmni: false })
  expect(saved.ok).toBe(true)
  const config = read()
  expect(config.provider).toBeUndefined()
  expect(config.providers.deepai.settings.apiKey).toBe("deepai-key")
  expect(config.providers.deepai.headers["api-key"]).toBe("deepai-key")
  expect(config.providers.deepai.models.one.name).toBe("One")
  expect(config.providers.omniroute.settings.baseURL).toBe("https://gateway.example/v1")
  expect(config.providers.omniroute.settings.apiKey).toBe("omni-key")
  expect(config.providers.omniroute.models).toEqual({})
  expect(await providerStatus()).toEqual({
    deepai: true,
    deepaiKey: true,
    omniroute: true,
    omnirouteKey: true,
    omnirouteUrl: "https://gateway.example/v1",
  })
})

test("a config written by 2.2.26 with singular provider is migrated without losing its key", async () => {
  writeFileSync(
    file,
    JSON.stringify({ provider: { deepai: { name: "DeepAI", settings: { apiKey: "old-key" } } } }, null, 2),
    "utf8",
  )
  const result = await ensureProviders()
  expect(result.added).toEqual(["omniroute"])
  const config = read()
  expect(config.provider).toBeUndefined()
  expect(config.providers.deepai.settings.apiKey).toBe("old-key")
  expect(config.providers.omniroute.name).toBe("OmniRoute")
  expect(await providerStatus()).toEqual({
    deepai: true,
    deepaiKey: true,
    omniroute: true,
    omnirouteKey: false,
    omnirouteUrl: "https://old.example/v1",
  })
})

test("DeepAI browser login exchanges the callback and stores the OAuth key", async () => {
  let resolveOpened!: (url: string) => void
  const opened = new Promise<string>((resolve) => {
    resolveOpened = resolve
  })
  const realFetch = globalThis.fetch
  globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    if (String(input).includes("/desktop_auth/exchange/"))
      return new Response(JSON.stringify({ api_key: "oauth-key", username: "tester" }), {
        status: 200,
        headers: { "content-type": "application/json" },
      })
    return realFetch(input, init)
  }) as typeof fetch
  try {
    const login = deepaiLogin(async (url: string) => resolveOpened(url))
    const auth = new URL(await opened)
    const callback = new URL("http://127.0.0.1/auth-callback")
    callback.port = auth.searchParams.get("port") ?? ""
    callback.searchParams.set("code", "one-time-code")
    callback.searchParams.set("state", auth.searchParams.get("state") ?? "")
    await new Promise<void>((resolve, reject) => {
      const request = require("node:http").get(callback, (response: { resume: () => void; on: (event: string, fn: () => void) => void }) => {
        response.resume()
        response.on("end", () => resolve())
      })
      request.on("error", reject)
    })
    expect(await login).toEqual({ ok: true, message: "DeepAI connected (tester)." })
    expect(read().providers.deepai.settings.apiKey).toBe("oauth-key")
    expect(read().providers.deepai.headers["api-key"]).toBe("oauth-key")
  } finally {
    globalThis.fetch = realFetch
  }
})

test("OmniRoute accepts a local address without /v1 and reads its models", async () => {
  const server = createServer((request, response) => {
    if (request.url === "/v1/models") {
      response.writeHead(200, { "content-type": "application/json" })
      response.end(JSON.stringify({ data: [{ id: "local-model", context_length: 32000 }] }))
      return
    }
    response.writeHead(404).end()
  })
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", () => resolve()))
  const address = server.address()
  if (!address || typeof address === "string") throw new Error("no test port")
  try {
    const saved = await saveProviders({
      deepaiKey: "",
      omnirouteUrl: `http://127.0.0.1:${address.port}`,
      omnirouteKey: "local-key",
    })
    expect(saved.ok).toBe(true)
    const omniroute = read().providers.omniroute
    expect(omniroute.settings.baseURL).toBe(`http://127.0.0.1:${address.port}/v1`)
    expect(omniroute.settings.apiKey).toBe("local-key")
    expect(omniroute.models["local-model"].limit.context).toBe(32000)
  } finally {
    server.close()
  }
})
