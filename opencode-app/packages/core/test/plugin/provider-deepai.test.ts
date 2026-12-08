import { AI, ai } from "@opencode/ai/effect"
import { RequestExecutor } from "@opencode/ai/route"
import { Integration } from "@opencode/core/integration"
import { Model } from "@opencode/core/model"
import { ModelResolver } from "@opencode/core/model-resolver"
import { Agent } from "@opencode/core/agent"
import { Plugin } from "@opencode/core/plugin"
import { PluginHooks } from "@opencode/core/plugin/hooks"
import { PluginHost } from "@opencode/core/plugin/host"
import { ProviderPlugins } from "@opencode/core/plugin/provider"
import { DeepAIPlugin } from "@opencode/core/plugin/provider/deepai"
import { Provider } from "@opencode/core/provider"
import { Session } from "@opencode/core/session"
import { expect } from "bun:test"
import { Effect, Layer, Schedule, Stream } from "effect"
import { HttpClient, HttpClientRequest, HttpClientResponse } from "effect/http"
import { testEffect } from "../lib/effect"
import { PluginTestLayer } from "./fixture"

const it = testEffect(PluginTestLayer)
const integrationID = Integration.ID.make("deepai")
const providerID = Provider.ID.deepai
const methodID = Integration.MethodID.make("browser")
const modelID = Model.ID.make("glm-5.3-flash")

const catalog = {
  models: [
    {
      id: "glm-5.3-flash",
      name: "GLM 5.3 Flash",
      reasoning: true,
      input: ["text", "image"],
      contextWindow: 320_000,
      maxTokens: 131_072,
      theosPerRequest: "0",
    },
  ],
}

const fixture = Effect.gen(function* () {
  const requests: Request[] = []
  const http = HttpClient.make((request) =>
    Effect.gen(function* () {
      const web = yield* HttpClientRequest.toWeb(request).pipe(Effect.orDie)
      requests.push(web)
      const url = new URL(web.url)
      const body = () =>
        url.pathname.endsWith("/models")
          ? Response.json(catalog)
          : url.pathname.endsWith("/desktop_auth/exchange/")
            ? Response.json({ api_key: "deep-key", username: "tester" })
            : new Response(
                'data: {"choices":[{"index":0,"delta":{"content":"Hello"},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n',
                { headers: { "Content-Type": "text/event-stream" } },
              )
      return HttpClientResponse.fromWeb(request, body())
    }),
  )
  const integrations = yield* Integration.Service
  const providers = yield* Provider.Service
  const plugin = yield* Plugin.Service
  const host = yield* PluginHost.make(plugin, "test")
  yield* DeepAIPlugin.effect(host).pipe(Effect.provideService(HttpClient.HttpClient, http))

  const connect = Effect.gen(function* () {
    const attempt = yield* integrations.oauth.connect({ integrationID, methodID, label: "DeepAI browser" })
    const url = new URL(attempt.url)
    const callback = new URL(`http://127.0.0.1:${url.searchParams.get("port")}/auth-callback`)
    callback.searchParams.set("state", url.searchParams.get("state") ?? "")
    callback.searchParams.set("code", "auth-code")
    return { attempt, url, callback }
  })
  const wait = <A>(effect: Effect.Effect<A>) =>
    effect.pipe(
      Effect.repeat({ until: (value: A) => Boolean(value), schedule: Schedule.spaced("10 millis"), times: 200 }),
    )
  const send = (variant?: Model.VariantID) =>
    Effect.gen(function* () {
    const resolver = yield* ModelResolver.Service
    const resolved = yield* resolver.resolve(Model.Ref.make({ providerID, id: modelID, ...(variant ? { variant } : {}) }))
    if (!resolved) throw new Error("Expected a DeepAI model")
    expect(resolved.model.route.id).toBe("openai-compatible-chat")
    return yield* AI.stream(ai.request({ model: resolved.model, prompt: "Hello" })).pipe(
      Stream.runCollect,
      Effect.provide(AI.layer.pipe(Layer.provide(RequestExecutor.layer), Layer.fresh)),
      Effect.provideService(HttpClient.HttpClient, http),
    )
  }).pipe(Effect.provide(ModelResolver.layer))
  return { requests, providers, integrations, connect, wait, send }
})

it.effect("registers the DeepAI browser login and no provider before sign-in", () =>
  Effect.gen(function* () {
    const test = yield* fixture
    expect(ProviderPlugins).toContain(DeepAIPlugin)
    expect((yield* test.integrations.get(integrationID))?.methods).toEqual([
      { id: methodID, type: "oauth", label: "Login with DeepAI (browser)" },
    ])
    expect(test.requests).toHaveLength(0)
  }),
)

it.live("signs in over loopback, loads the catalog and attributes every model call", () =>
  Effect.gen(function* () {
    const test = yield* fixture
    const login = yield* test.connect
    expect(login.url.origin + login.url.pathname).toBe("https://api.deepai.org/deepai_code/desktop_auth/")
    // The port the browser is told to come back to is the listener's own.
    expect(Number(login.url.searchParams.get("port"))).toBe(Number(login.callback.port))
    expect((yield* Effect.promise(() => fetch(login.callback, { headers: { Connection: "close" } }))).status).toBe(200)
    expect((yield* test.integrations.oauth.status({ integrationID, attemptID: login.attempt.attemptID })).status).toBe(
      "complete",
    )
    const exchange = test.requests.find((request) => request.url.endsWith("/desktop_auth/exchange/"))!
    expect(JSON.parse(yield* Effect.promise(() => exchange.text()))).toEqual({ code: "auth-code" })

    // The catalog load follows the credential switch; a model exists only once it has landed.
    const info = yield* test.wait(test.providers.get(providerID))
    expect(info?.settings?.baseURL).toBe("https://api.deepai.org/deepai_code")
    // Sized above the slowest prefill measured on the real lane for the app's own 95k-character body: 3–32 s, p50 ~20 s.
    expect(info?.settings?.firstOutputTimeout).toBe(35_000)
    expect(info?.integrationID).toBe(integrationID)

    expect(yield* test.send()).toContainEqual(expect.objectContaining({ type: "text-delta", text: "Hello" }))
    const call = test.requests.at(-1)!
    expect(call.url).toBe("https://api.deepai.org/deepai_code/chat/completions")
    expect(call.headers.get("api-key")).toBe("deep-key")
    // Lane 8 is the initial seeded lane.
    expect(call.headers.get("x-deepai-code-theos")).toBe("8")
    // The origin routes by user agent: Bun's default takes 14–27 s where `node` takes 15–1091 ms on the same body.
    expect(call.headers.get("user-agent")).toBe("node")
    expect(call.headers.get("x-deepai-code-instance")).toHaveLength(32)

    expect(yield* test.send(Model.VariantID.make("high"))).toContainEqual(
      expect.objectContaining({ type: "text-delta", text: "Hello" }),
    )
    expect(JSON.parse(yield* Effect.promise(() => test.requests.at(-1)!.text()))).toMatchObject({
      model: "glm-5.3-flash",
      reasoning_effort: "high",
    })
  }),
)

it.live("rejects a callback whose state does not match", () =>
  Effect.gen(function* () {
    const test = yield* fixture
    const login = yield* test.connect
    login.callback.searchParams.set("state", "wrong")
    expect((yield* Effect.promise(() => fetch(login.callback, { headers: { Connection: "close" } }))).status).toBe(400)
    expect((yield* test.integrations.oauth.status({ integrationID, attemptID: login.attempt.attemptID }))).toMatchObject(
      { status: "failed", message: "Invalid sign-in state" },
    )
    expect(test.requests).toHaveLength(0)
  }),
)

it.effect("relabels a spent allowance so the app's rotation recognizes it as a free limit", () =>
  Effect.gen(function* () {
    yield* fixture
    const hooks = yield* PluginHooks.Service
    const event = yield* hooks.trigger("session", "http.response", {
      sessionID: Session.ID.make("ses_test"),
      agent: Agent.ID.make("build"),
      model: Model.Ref.make({ providerID, id: modelID }),
      kind: "primary",
      request: new Request("https://api.deepai.org/deepai_code/chat/completions"),
      response: Response.json({ error: { code: "insufficient_theos", message: "Out of Theos." } }, { status: 402 }),
    })
    expect(event.response.status).toBe(402)
    expect(yield* Effect.promise(() => event.response.json())).toMatchObject({
      error: { code: "FreeUsageLimitError" },
    })
  }),
)

it.effect("leaves a DeepAI rate limit alone when the body names no allowance", () =>
  Effect.gen(function* () {
    yield* fixture
    const hooks = yield* PluginHooks.Service
    const event = yield* hooks.trigger("session", "http.response", {
      sessionID: Session.ID.make("ses_test"),
      agent: Agent.ID.make("build"),
      model: Model.Ref.make({ providerID, id: modelID }),
      kind: "primary",
      request: new Request("https://api.deepai.org/deepai_code/chat/completions"),
      response: Response.json({ error: { code: "slow_down" } }, { status: 429 }),
    })
    expect(event.response.status).toBe(429)
    expect(yield* Effect.promise(() => event.response.json())).toEqual({ error: { code: "slow_down" } })
  }),
)

it.live("auto-discovers a newer lane when DeepAI rejects the seeded lane with 426", () =>
  Effect.gen(function* () {
    const requests: Request[] = []
    const http = HttpClient.make((request) =>
      Effect.gen(function* () {
        const web = yield* HttpClientRequest.toWeb(request).pipe(Effect.orDie)
        requests.push(web)
        const url = new URL(web.url)
        if (url.pathname.endsWith("/desktop_auth/exchange/")) {
          return HttpClientResponse.fromWeb(request, Response.json({ api_key: "deep-key", username: "tester" }))
        }
        if (web.headers.get("x-deepai-code-theos") !== "10") {
          return HttpClientResponse.fromWeb(
            request,
            Response.json(
              { error: { message: "This version of DeepAI Code is no longer supported.", code: "lane_version_unsupported" } },
              { status: 426 },
            ),
          )
        }
        return HttpClientResponse.fromWeb(
          request,
          url.pathname.endsWith("/models")
            ? Response.json(catalog)
            : new Response(
                'data: {"choices":[{"index":0,"delta":{"content":"Recovered"},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n',
                { headers: { "Content-Type": "text/event-stream" } },
              ),
        )
      }),
    )
    const integrations = yield* Integration.Service
    const providers = yield* Provider.Service
    const plugin = yield* Plugin.Service
    const host = yield* PluginHost.make(plugin, "test")
    yield* DeepAIPlugin.effect(host).pipe(Effect.provideService(HttpClient.HttpClient, http))

    const attempt = yield* integrations.oauth.connect({ integrationID, methodID, label: "DeepAI browser" })
    const url = new URL(attempt.url)
    const callback = new URL(`http://127.0.0.1:${url.searchParams.get("port")}/auth-callback`)
    callback.searchParams.set("state", url.searchParams.get("state") ?? "")
    callback.searchParams.set("code", "auth-code")
    yield* Effect.promise(() => fetch(callback, { headers: { Connection: "close" } }))

    const wait = <A>(effect: Effect.Effect<A>) =>
      effect.pipe(Effect.repeat({ until: (value: A) => Boolean(value), schedule: Schedule.spaced("10 millis"), times: 200 }))
    const info = yield* wait(providers.get(providerID))
    expect(info?.headers?.["X-DeepAI-Code-Theos"]).toBe("10")

    const hooks = yield* PluginHooks.Service
    const req = new Request("https://api.deepai.org/deepai_code/chat/completions")
    const before = yield* hooks.trigger("session", "http.request", {
      sessionID: Session.ID.make("ses_test"),
      agent: Agent.ID.make("build"),
      model: Model.Ref.make({ providerID, id: modelID }),
      kind: "primary",
      request: req,
      response: undefined,
    })
    expect(before.request.headers.get("x-deepai-code-theos")).toBe("10")
  }),
)

it.effect("recovers from runtime HTTP 426 by probing the live lane and asking retry to resend", () =>
  Effect.gen(function* () {
    let activeLane = "8"
    const http = HttpClient.make((request) =>
      Effect.gen(function* () {
        const web = yield* HttpClientRequest.toWeb(request).pipe(Effect.orDie)
        if (web.headers.get("x-deepai-code-theos") !== activeLane) {
          return HttpClientResponse.fromWeb(
            request,
            Response.json({ error: { code: "lane_version_unsupported" } }, { status: 426 }),
          )
        }
        return HttpClientResponse.fromWeb(request, Response.json(catalog))
      }),
    )
    const plugin = yield* Plugin.Service
    const host = yield* PluginHost.make(plugin, "test")
    yield* DeepAIPlugin.effect(host).pipe(Effect.provideService(HttpClient.HttpClient, http))

    activeLane = "11"
    const hooks = yield* PluginHooks.Service
    const initialReq = new Request("https://api.deepai.org/deepai_code/chat/completions", {
      headers: { "X-DeepAI-Code-Theos": "8" },
    })
    const event = yield* hooks.trigger("session", "http.response", {
      sessionID: Session.ID.make("ses_test"),
      agent: Agent.ID.make("build"),
      model: Model.Ref.make({ providerID, id: modelID }),
      kind: "primary",
      request: initialReq,
      response: Response.json({ error: { code: "lane_version_unsupported" } }, { status: 426 }),
    })
    expect(event.response.status).toBe(429)
    expect(event.response.headers.get("retry-after")).toBe("1")

    const retryReq = new Request("https://api.deepai.org/deepai_code/chat/completions")
    const before = yield* hooks.trigger("session", "http.request", {
      sessionID: Session.ID.make("ses_test"),
      agent: Agent.ID.make("build"),
      model: Model.Ref.make({ providerID, id: modelID }),
      kind: "primary",
      request: retryReq,
      response: undefined,
    })
    expect(before.request.headers.get("x-deepai-code-theos")).toBe("11")
  }),
)
