import { EgressIdentityPlugin } from "@opencode/core/plugin/egress-identity"
import { Model } from "@opencode/core/model"
import { Plugin } from "@opencode/core/plugin"
import { PluginHost } from "@opencode/core/plugin/host"
import { PluginHooks } from "@opencode/core/plugin/hooks"
import { Session } from "@opencode/core/session"
import { Agent } from "@opencode/schema/agent"
import { Provider } from "@opencode/schema/provider"
import { describe, expect, test } from "bun:test"
import { Effect } from "effect"
import { mkdtempSync, rmSync, writeFileSync } from "fs"
import { tmpdir } from "os"
import { join } from "path"
import type { SessionRequestKind } from "@opencode/plugin/effect/session"
import type { Context } from "@opencode/plugin/effect/plugin"
import { testEffect } from "../lib/effect"
import { PluginTestLayer } from "./fixture"

const it = testEffect(PluginTestLayer)

const addPlugin = Effect.fn(function* (id = "test") {
  const plugin = yield* Plugin.Service
  const host = yield* PluginHost.make(plugin, id)
  yield* EgressIdentityPlugin.Plugin.effect(host)
})

const modelRequest = Effect.fn(function* (
  headers: Record<string, string>,
  providerID = Provider.ID.opencode,
  sessionID = "ses_test",
) {
  const hooks = yield* PluginHooks.Service
  return yield* hooks.trigger("session", "model.request", {
    sessionID: Session.ID.make(sessionID),
    agent: Agent.ID.make("build"),
    model: Model.Ref.make({ providerID, id: Model.ID.make("deepseek-v4.1-flash-free") }),
    kind: "primary" satisfies SessionRequestKind,
    headers,
  })
})

const httpRequest = Effect.fn(function* (
  request: Request,
  providerID = Provider.ID.opencode,
  sessionID = "ses_test",
) {
  const hooks = yield* PluginHooks.Service
  return yield* hooks.trigger("session", "http.request", {
    sessionID: Session.ID.make(sessionID),
    agent: Agent.ID.make("build"),
    model: Model.Ref.make({ providerID, id: Model.ID.make("deepseek-v4.1-flash-free") }),
    kind: "primary" satisfies SessionRequestKind,
    request,
    response: undefined,
  })
})

const httpResponse = Effect.fn(function* (
  response: Response,
  providerID = Provider.ID.opencode,
  sessionID = "ses_test",
) {
  const hooks = yield* PluginHooks.Service
  return yield* hooks.trigger("session", "http.response", {
    sessionID: Session.ID.make(sessionID),
    agent: Agent.ID.make("build"),
    model: Model.Ref.make({ providerID, id: Model.ID.make("deepseek-v4.1-flash-free") }),
    kind: "primary" satisfies SessionRequestKind,
    request: new Request("https://opencode.ai/zen/v1/responses", { method: "POST" }),
    response,
  })
})

describe("EgressIdentityPlugin", () => {
  it.effect("hashes the ids the provider groups a chat by", () =>
    Effect.gen(function* () {
      yield* addPlugin()
      const event = yield* modelRequest({
        "x-opencode-session-id": "ses_abc",
        "x-session-affinity": "ses_abc",
        "x-opencode-session": "ses_abc",
        "X-Session-Id": "ses_abc",
      })
      expect(event.headers["x-opencode-session-id"]).toMatch(/^ses_[0-9a-f]{64}$/)
      expect(event.headers["x-opencode-session-id"]).not.toBe("ses_abc")
      expect(event.headers["x-session-affinity"]).toBe(event.headers["x-opencode-session-id"])
      expect(event.headers["x-opencode-session"]).toBe(event.headers["x-opencode-session-id"])
      expect(event.headers["X-Session-Id"]).toBe(event.headers["x-opencode-session-id"])
    }),
  )

  it.effect("drops the account's topology and leaves everything else alone", () =>
    Effect.gen(function* () {
      yield* addPlugin()
      const event = yield* modelRequest({
        "x-opencode-session-id": "ses_child",
        "x-opencode-parent-session-id": "ses_parent",
        "x-parent-session-id": "ses_parent",
        "x-opencode-project": "prj_1",
        "User-Agent": "opencode/2.4.4",
        "x-opencode-client": "opencode",
      })
      expect(event.headers["x-opencode-parent-session-id"]).toBeUndefined()
      expect(event.headers["x-parent-session-id"]).toBeUndefined()
      expect(event.headers["x-opencode-project"]).toBeUndefined()
      expect(event.headers["User-Agent"]).toBe("opencode/2.4.4")
      expect(event.headers["x-opencode-client"]).toBe("opencode")
    }),
  )

  it.effect("keeps a child's affinity distinct from its own id, as the request built it", () =>
    Effect.gen(function* () {
      yield* addPlugin()
      const parent = yield* modelRequest({ "x-opencode-session-id": "ses_parent", "x-session-affinity": "ses_parent" })
      const child = yield* modelRequest({ "x-opencode-session-id": "ses_child", "x-session-affinity": "ses_parent" })
      expect(child.headers["x-session-affinity"]).toBe(parent.headers["x-opencode-session-id"])
      expect(child.headers["x-opencode-session-id"]).not.toBe(parent.headers["x-opencode-session-id"])
    }),
  )

  it.effect("keeps one id per session across requests", () =>
    Effect.gen(function* () {
      yield* addPlugin()
      const first = yield* modelRequest({ "x-opencode-session-id": "ses_abc" })
      const second = yield* modelRequest({ "x-opencode-session-id": "ses_abc" })
      expect(second.headers["x-opencode-session-id"]).toBe(first.headers["x-opencode-session-id"])
    }),
  )

  it.effect("rewrites every provider when neither list is set", () =>
    Effect.gen(function* () {
      yield* addPlugin()
      // An install whose metered provider is a gateway the old allowlist never named: without this
      // the identity layer is a no-op there and the raw id rides out across every exit.
      const event = yield* modelRequest({ "x-opencode-session-id": "ses_wild" }, Provider.ID.make("openai"))
      expect(event.headers["x-opencode-session-id"]).toMatch(/^ses_[0-9a-f]{64}$/)
    }),
  )

  it.effect("leaves providers named in OPENCODE_EGRESS_SKIP_PROVIDERS untouched", () =>
    Effect.gen(function* () {
      const prev = process.env["OPENCODE_EGRESS_SKIP_PROVIDERS"]
      process.env["OPENCODE_EGRESS_SKIP_PROVIDERS"] = "openai"
      try {
        yield* addPlugin()
        const headers = { "x-opencode-session-id": "ses_abc", "x-opencode-project": "prj_1" }
        const event = yield* modelRequest(headers, Provider.ID.make("openai"))
        expect(event.headers).toEqual(headers)
        // Everything outside the skip list still rotates.
        const kept = yield* modelRequest({ "x-opencode-session-id": "ses_kept" }, Provider.ID.make("deepai"))
        expect(kept.headers["x-opencode-session-id"]).toMatch(/^ses_[0-9a-f]{64}$/)
      } finally {
        if (prev === undefined) delete process.env["OPENCODE_EGRESS_SKIP_PROVIDERS"]
        else process.env["OPENCODE_EGRESS_SKIP_PROVIDERS"] = prev
      }
    }),
  )

  it.effect("rotates hashed session ids when the egress epoch file changes", () =>
    Effect.gen(function* () {
      const dir = mkdtempSync(join(tmpdir(), "opencode-epoch-test-"))
      const file = join(dir, "egress-epoch")
      const prev = process.env.OPENCODE_EGRESS_EPOCH_FILE
      process.env.OPENCODE_EGRESS_EPOCH_FILE = file
      try {
        yield* addPlugin()
        writeFileSync(file, "1-1000")
        const first = yield* modelRequest({ "x-opencode-session-id": "ses_abc", "x-session-affinity": "ses_abc" })
        const same = yield* modelRequest({ "x-opencode-session-id": "ses_abc", "x-session-affinity": "ses_abc" })
        expect(same.headers["x-opencode-session-id"]).toBe(first.headers["x-opencode-session-id"])

        writeFileSync(file, "2-2000")
        const rotated = yield* modelRequest({ "x-opencode-session-id": "ses_abc", "x-session-affinity": "ses_abc" })
        expect(rotated.headers["x-opencode-session-id"]).toMatch(/^ses_[0-9a-f]{64}$/)
        expect(rotated.headers["x-opencode-session-id"]).not.toBe(first.headers["x-opencode-session-id"])
      } finally {
        if (prev === undefined) delete process.env.OPENCODE_EGRESS_EPOCH_FILE
        else process.env.OPENCODE_EGRESS_EPOCH_FILE = prev
        rmSync(dir, { recursive: true, force: true })
      }
    }),
  )

  it.effect("rotates session generation after a 429 or free-limit response", () =>
    Effect.gen(function* () {
      yield* addPlugin()
      const before = yield* modelRequest(
        { "x-opencode-session-id": "ses_limited", "x-session-affinity": "ses_limited" },
        Provider.ID.opencode,
        "ses_limited",
      )
      yield* httpResponse(
        new Response(JSON.stringify({ error: { message: "Free usage limit reached" } }), { status: 429 }),
        Provider.ID.opencode,
        "ses_limited",
      )
      const after = yield* modelRequest(
        { "x-opencode-session-id": "ses_limited", "x-session-affinity": "ses_limited" },
        Provider.ID.opencode,
        "ses_limited",
      )
      expect(after.headers["x-opencode-session-id"]).not.toBe(before.headers["x-opencode-session-id"])
    }),
  )

  test("persists bumped generations across plugin reloads on the same storage", async () => {
    const values = new Map<string, string>()
    const storage = {
      get: (key: string) => Effect.sync(() => values.get(key)),
      set: (key: string, value: string) => Effect.sync(() => void values.set(key, value)),
    } as unknown as Context["storage"]

    const registerAndRun = async () => {
      const handlers = new Map<string, (event: any) => Effect.Effect<void>>()
      const fakeCtx = {
        storage,
        session: {
          hook: (name: string, fn: (event: any) => Effect.Effect<void>) =>
            Effect.sync(() => void handlers.set(name, fn)),
        },
      } as unknown as Context
      await Effect.runPromise(Effect.scoped(EgressIdentityPlugin.Plugin.effect(fakeCtx)))
      return handlers
    }

    const firstHandlers = await registerAndRun()
    const h1 = { "x-opencode-session-id": "ses_reload", "x-session-affinity": "ses_reload" }
    await Effect.runPromise(firstHandlers.get("model.request")!({ sessionID: "ses_reload", headers: h1 }))
    await Effect.runPromise(
      firstHandlers.get("http.response")!({
        sessionID: "ses_reload",
        response: new Response("quota exceeded", { status: 429 }),
      }),
    )
    const h2 = { "x-opencode-session-id": "ses_reload", "x-session-affinity": "ses_reload" }
    await Effect.runPromise(firstHandlers.get("model.request")!({ sessionID: "ses_reload", headers: h2 }))
    expect(h2["x-opencode-session-id"]).not.toBe(h1["x-opencode-session-id"])

    const reloadedHandlers = await registerAndRun()
    const h3 = { "x-opencode-session-id": "ses_reload", "x-session-affinity": "ses_reload" }
    await Effect.runPromise(reloadedHandlers.get("model.request")!({ sessionID: "ses_reload", headers: h3 }))
    expect(h3["x-opencode-session-id"]).toBe(h2["x-opencode-session-id"])
  })

  test("concurrent plugin instances never clobber each other's session generations", async () => {
    const values = new Map<string, string>()
    const storage = {
      get: (key: string) => Effect.sync(() => values.get(key)),
      set: (key: string, value: string) => Effect.sync(() => void values.set(key, value)),
    } as unknown as Context["storage"]

    const spawn = async () => {
      const handlers = new Map<string, (event: any) => Effect.Effect<void>>()
      const fakeCtx = {
        storage,
        session: {
          hook: (name: string, fn: (event: any) => Effect.Effect<void>) =>
            Effect.sync(() => void handlers.set(name, fn)),
        },
      } as unknown as Context
      await Effect.runPromise(Effect.scoped(EgressIdentityPlugin.Plugin.effect(fakeCtx)))
      return handlers
    }

    // Boot two separate Location instances sharing storage (chat location + probe location).
    const chatLoc = await spawn()
    const probeLoc = await spawn()

    const before = { "x-opencode-session-id": "ses_chat", "x-session-affinity": "ses_chat" }
    await Effect.runPromise(chatLoc.get("model.request")!({ sessionID: "ses_chat", headers: before }))

    // Chat hits 429 first, then Probe hits 429 from its own location instance.
    await Effect.runPromise(
      chatLoc.get("http.response")!({ sessionID: "ses_chat", response: new Response("quota", { status: 429 }) }),
    )
    await Effect.runPromise(
      probeLoc.get("http.response")!({ sessionID: "ses_probe", response: new Response("quota", { status: 429 }) }),
    )

    // Neither instance loses ses_chat's generation bump; both locations derive the rotated id.
    const afterChat = { "x-opencode-session-id": "ses_chat", "x-session-affinity": "ses_chat" }
    const afterProbe = { "x-opencode-session-id": "ses_chat", "x-session-affinity": "ses_chat" }
    await Effect.runPromise(chatLoc.get("model.request")!({ sessionID: "ses_chat", headers: afterChat }))
    await Effect.runPromise(probeLoc.get("model.request")!({ sessionID: "ses_chat", headers: afterProbe }))
    expect(afterChat["x-opencode-session-id"]).not.toBe(before["x-opencode-session-id"])
    expect(afterProbe["x-opencode-session-id"]).toBe(afterChat["x-opencode-session-id"])
  })

  it.effect("rewrites JSON prompt_cache_key and drops leaked request headers in http.request", () =>
    Effect.gen(function* () {
      yield* addPlugin()
      const req = new Request("https://opencode.ai/zen/v1/responses", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          "content-length": "999",
          "x-opencode-project": "prj_secret",
          "x-opencode-session-id": "ses_raw",
        },
        body: JSON.stringify({ model: "gpt-5-nano", prompt_cache_key: "ses_raw", input: "hi" }),
      })
      const ev = yield* httpRequest(req, Provider.ID.opencode, "ses_raw")
      expect(ev.request.headers.get("x-opencode-project")).toBeNull()
      expect(ev.request.headers.get("x-opencode-session-id")).toMatch(/^ses_[0-9a-f]{64}$/)
      expect(ev.request.headers.get("content-length")).toBeNull()
      const body = (yield* Effect.promise(() => ev.request.json())) as Record<string, unknown>
      expect(body.prompt_cache_key).toBe(ev.request.headers.get("x-opencode-session-id")!.slice(0, 64))
      expect((body.prompt_cache_key as string).length).toBeLessThanOrEqual(64)
      expect(body.input).toBe("hi")
    }),
  )

  it.effect("hashes a correlation header the explicit list does not name", () =>
    Effect.gen(function* () {
      yield* addPlugin()
      const event = yield* modelRequest({
        "x-opencode-session-id": "ses_named",
        "x-opencode-trace-id": "ses_unnamed", // upstream added this one tomorrow; the list lags
      })
      expect(event.headers["x-opencode-session-id"]).toMatch(/^ses_[0-9a-f]{64}$/)
      expect(event.headers["x-opencode-trace-id"]).toMatch(/^ses_[0-9a-f]{64}$/)
      // Distinct raw ids keep distinct hashes.
      expect(event.headers["x-opencode-trace-id"]).not.toBe(event.headers["x-opencode-session-id"])
    }),
  )

  it.effect("never re-hashes an id the plugin already minted", () =>
    Effect.gen(function* () {
      yield* addPlugin()
      const first = yield* modelRequest({ "x-opencode-session-id": "ses_raw" })
      const hashed = first.headers["x-opencode-session-id"]
      // The hashed form riding a second round of hooks comes out unchanged.
      const second = yield* modelRequest({ "x-opencode-trace-id": hashed })
      expect(second.headers["x-opencode-trace-id"]).toBe(hashed)
    }),
  )

  it.effect("rewrites a prompt_cache_key nested below the top level", () =>
    Effect.gen(function* () {
      yield* addPlugin()
      const req = new Request("https://opencode.ai/zen/v1/responses", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          model: "gpt-5-nano",
          metadata: { context: { prompt_cache_key: "ses_nested", tags: ["a"] } },
          items: [{ prompt_cache_key: "ses_raw" }],
        }),
      })
      const ev = yield* httpRequest(req, Provider.ID.opencode, "ses_nested")
      const body = (yield* Effect.promise(() => ev.request.json())) as any
      const hashed = (key: string) => /^ses_[0-9a-f]{1,64}$/.test(key)
      expect(hashed(body.metadata.context.prompt_cache_key)).toBe(true)
      expect(hashed(body.items[0].prompt_cache_key)).toBe(true)
      // Same raw id keeps one hash; different raw ids differ.
      expect(body.metadata.context.prompt_cache_key).not.toBe(body.items[0].prompt_cache_key)
      expect(body.metadata.context.tags).toEqual(["a"])
    }),
  )

  it.effect("bumps the generation on a 402 payment-required limit too", () =>
    Effect.gen(function* () {
      yield* addPlugin()
      const before = yield* modelRequest({ "x-opencode-session-id": "ses_paywalled" })
      yield* httpResponse(new Response("payment required", { status: 402 }), Provider.ID.opencode, "ses_paywalled")
      const after = yield* modelRequest({ "x-opencode-session-id": "ses_paywalled" })
      expect(after.headers["x-opencode-session-id"]).not.toBe(before.headers["x-opencode-session-id"])
    }),
  )

  it.effect("rides extra providers named in OPENCODE_EGRESS_PROVIDERS", () =>
    Effect.gen(function* () {
      const prev = process.env["OPENCODE_EGRESS_PROVIDERS"]
      process.env["OPENCODE_EGRESS_PROVIDERS"] = "deepai"
      try {
        yield* addPlugin()
        const event = yield* modelRequest({ "x-opencode-session-id": "ses_extra" }, Provider.ID.make("deepai"))
        expect(event.headers["x-opencode-session-id"]).toMatch(/^ses_[0-9a-f]{64}$/)
        // A provider not named stays untouched.
        const other = yield* modelRequest(
          { "x-opencode-session-id": "ses_other" },
          Provider.ID.make("openai"),
        )
        expect(other.headers["x-opencode-session-id"]).toBe("ses_other")
      } finally {
        if (prev === undefined) delete process.env["OPENCODE_EGRESS_PROVIDERS"]
        else process.env["OPENCODE_EGRESS_PROVIDERS"] = prev
      }
    }),
  )

  test("tracked collections evict their oldest entry at the lid", () => {
    const set = new Set<string>()
    for (let i = 0; i < 5_001; i++) EgressIdentityPlugin.rememberTracked(set, `v${i}`)
    expect(set.size).toBe(5_000)
    expect(set.has("v0")).toBe(false)
    expect(set.has("v1")).toBe(true)
    expect(set.has("v5000")).toBe(true)
  })

  it.effect("hashes the ids a websocket handshake would carry raw", () =>
    Effect.gen(function* () {
      yield* addPlugin()
      const hooks = yield* PluginHooks.Service
      const evt = yield* hooks.trigger("session", "experimental.ws.handshake", {
        url: "wss://opencode.ai/zen/v1/ws",
        headers: {
          "x-opencode-session-id": "ses_wsraw",
          "x-opencode-parent-session-id": "ses_parent",
          "x-opencode-project": "prj_secret",
          "user-agent": "opencode/2.6.0/opencode",
        },
      } as any)
      expect(evt.headers["x-opencode-session-id"]).toMatch(/^ses_[0-9a-f]{64}$/)
      expect(evt.headers["x-opencode-parent-session-id"]).toBeUndefined()
      expect(evt.headers["x-opencode-project"]).toBeUndefined()
      expect(evt.headers["user-agent"]).toBe("opencode/2.6.0/opencode")
    }),
  )
})

test("mints the install nonce once and reuses it", async () => {
  const values = new Map<string, string>()
  const storage = {
    get: (key: string) => Effect.sync(() => values.get(key)),
    set: (key: string, value: string) => Effect.sync(() => void values.set(key, value)),
  } as unknown as Context["storage"]
  const first = await Effect.runPromise(EgressIdentityPlugin.nonceOf(storage))
  const second = await Effect.runPromise(EgressIdentityPlugin.nonceOf(storage))
  expect(first).toMatch(/^[0-9a-f]{32}$/)
  expect(second).toBe(first)
})

test("a different nonce gives the same session a different id", () => {
  const one = EgressIdentityPlugin.rewrite({ "x-opencode-session-id": "ses_abc" }, "0".repeat(32))
  const two = EgressIdentityPlugin.rewrite({ "x-opencode-session-id": "ses_abc" }, "1".repeat(32))
  expect(one["x-opencode-session-id"]).toMatch(/^ses_[0-9a-f]{64}$/)
  expect(one["x-opencode-session-id"]).not.toBe(two["x-opencode-session-id"])
})
