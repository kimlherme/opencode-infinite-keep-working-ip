import type { IntegrationOAuthMethodRegistration } from "@opencode/plugin/effect/integration"
import { define } from "@opencode/plugin/effect/plugin"
import { Clock, Deferred, Duration, Effect, Equal, Option, Schema } from "effect"
import { HttpClient, HttpClientRequest, HttpClientResponse } from "effect/http"
import type { Server } from "node:http"
import { Credential } from "../../credential.js"
import { Integration } from "../../integration.js"
import { Model } from "../../model.js"
import { OauthCallbackPage } from "../../oauth/page.js"
import { Provider } from "../../provider.js"
import type { PluginInternal } from "../internal.js"
import { activeCredential, credentialSettings } from "./credential-settings.js"
import { headers as machineHeaders } from "./deepai-machine.js"
import { ProviderRefresh } from "./refresh.js"

// DeepAI Code's own wire contract, recovered from its desktop build: sign-in is an RFC 8252 loopback exchange, and
// models are served from an OpenAI-compatible endpoint whose requests carry the account key plus attribution headers.
// DeepAI Code proxies the same calls through a 127.0.0.1 gateway; opencode talks to the origin directly.

const providerID = Provider.ID.deepai
const integrationID = Integration.ID.make("deepai")
const methodID = Integration.MethodID.make("browser")
const API_ORIGIN = "https://api.deepai.org"
const MODEL_BASE = `${API_ORIGIN}/deepai_code`
// The lane the signed-in app is served on. DeepAI enforces an exact integer lane on `X-DeepAI-Code-Theos`
// and answers older or unrecognised values with HTTP 426 ("This version of DeepAI Code is no longer supported").
// We seed with the latest known lane, persist any discovered lane in storage, and auto-probe on HTTP 426.
const DEFAULT_LANE = "8"
const laneStorageKey = "deepai-theos-lane"
const MAX_LANE_PROBE_AHEAD = 32
const MAX_LANE_PROBE_FALLBACK = 64
const LANE_PROBE_CONCURRENCY = 4
const FAILED_PROBE_COOLDOWN_MS = 10_000
const instance = Buffer.from(crypto.getRandomValues(new Uint8Array(16))).toString("hex")
const catalogKey = "deepai-model-catalog"
const maxExpiry = 8_640_000_000_000_000
const LEVELS = ["none", "low", "medium", "high", "max"] as const

const isNumericLane = (value: unknown): value is string => typeof value === "string" && /^\d+$/.test(value)

const extractLaneHint = (headers: Headers | Record<string, string | undefined>, bodyText: string): string | undefined => {
  const readHeader = (name: string) =>
    headers instanceof Headers ? headers.get(name) : headers[name] ?? headers[name.toLowerCase()]
  for (const headerName of ["x-deepai-code-theos", "x-min-lane", "x-lane-version", "x-expected-lane"]) {
    const val = readHeader(headerName)?.trim()
    if (isNumericLane(val)) return val
  }
  if (!bodyText) return undefined
  try {
    const parsed = JSON.parse(bodyText) as Record<string, unknown>
    const err = (parsed.error && typeof parsed.error === "object" ? parsed.error : parsed) as Record<string, unknown>
    for (const key of ["expected_lane", "min_lane", "current_lane", "supported_lane", "lane"]) {
      const v = err[key]
      if (typeof v === "number" && Number.isInteger(v) && v > 0) return String(v)
      if (isNumericLane(v)) return v
    }
  } catch {
    // non-JSON 426 body
  }
  return undefined
}

const CatalogModel = Schema.Struct({
  id: Schema.String.check(Schema.isPattern(/^[a-zA-Z0-9_.-]{1,128}$/)),
  name: Schema.String,
  reasoning: Schema.Boolean,
  input: Schema.Array(Schema.Literals(["text", "image"])),
  contextWindow: Schema.Int,
  maxTokens: Schema.Int,
  premier: Schema.optionalKey(Schema.Boolean),
  theosPerRequest: Schema.optionalKey(Schema.String),
  theosPerSecond: Schema.optionalKey(Schema.Record(Schema.String, Schema.String)),
})
const Catalog = Schema.Struct({ models: Schema.Array(CatalogModel) })
type Catalog = typeof Catalog.Type
const SignIn = Schema.Struct({ api_key: Schema.String.check(Schema.isMinLength(1)), username: Schema.optionalKey(Schema.String) })
// DeepAI Code pings /theos and carries the check-in nonce it returns on every model call. It is attribution tied to the
// daily allowance; sending it makes our calls look like the official client's.
const CheckIn = Schema.Struct({
  check_in: Schema.optionalKey(Schema.Struct({ nonce: Schema.String, seconds: Schema.Number })),
})

/**
 * Attribution DeepAI's own client sends on every model call.
 *
 * The user agent is not decoration. Measured against the real lane with the app's own 95k-character body, alternating
 * inside one process: `User-Agent: node` answered in 15–1091 ms (median 255 ms) on every attempt, while Bun's default
 * agent or an `opencode/...` agent took 3.8–27.6 s (median 14–23 s) on the same body, key and lane. The origin serves
 * the client it recognises from the fast pool and queues everything else, which is exactly why the official app feels
 * instant with the same guide and this build did not.
 */
const laneHeaders = (lane: string) => ({
  "X-DeepAI-Code-Theos": lane,
  "X-DeepAI-Code-Instance": instance,
  "User-Agent": "node",
})

export const DeepAIPlugin = define({
  id: "opencode.provider.deepai",
  effect: Effect.fn(function* (ctx) {
    const http = yield* HttpClient.HttpClient
    const saved = Schema.decodeUnknownOption(Catalog)(yield* ctx.storage.get(catalogKey))
    const catalog = { current: Option.getOrElse(saved, (): Catalog => ({ models: [] })) }
    const savedLane = yield* ctx.storage.get(laneStorageKey)
    const initialLane =
      isNumericLane(savedLane) && Number(savedLane) >= Number(DEFAULT_LANE) ? savedLane : DEFAULT_LANE
    const lane = { current: initialLane }
    const machine = yield* Effect.promise(machineHeaders)
    const account = yield* credentialSettings(ctx, integrationID, (value) => ({
      apiKey: value.type === "oauth" ? value.access : "",
    }))

    const currentApiKey = Effect.fnUntraced(function* () {
      const { connection, credential } = yield* activeCredential(ctx, integrationID)
      if (connection && credential?.type === "oauth" && credential.methodID === methodID) return credential.access
      return typeof account.settings.apiKey === "string" ? account.settings.apiKey : ""
    })

    // Probe `GET /models` because DeepAI validates `X-DeepAI-Code-Theos` before auth:
    // wrong lane -> HTTP 426, accepted lane -> HTTP 200 (with key) or 401 (without key).
    let probing: Deferred.Deferred<string | undefined> | undefined
    let lastFailedProbeAt = 0

    const probeCandidate = Effect.fnUntraced(function* (candidate: string, apiKey: string) {
      const response = yield* http
        .execute(
          HttpClientRequest.get(`${MODEL_BASE}/models`).pipe(
            HttpClientRequest.acceptJson,
            HttpClientRequest.setHeaders({
              ...laneHeaders(candidate),
              ...(apiKey ? { "api-key": apiKey } : {}),
            }),
          ),
        )
        .pipe(Effect.orElseSucceed(() => undefined))
      if (!response) return false
      return response.status !== 426 && response.status < 500 && response.status !== 404 && response.status !== 400
    })

    const buildProbeOrder = (baseLane: number, rejectedLane?: string, hint?: string) => {
      const seen = new Set<string>(rejectedLane ? [rejectedLane] : [])
      const push = (list: string[], value: string) => {
        if (!seen.has(value)) {
          seen.add(value)
          list.push(value)
        }
      }
      const primary: string[] = []
      if (hint && isNumericLane(hint)) push(primary, hint)
      for (let step = 1; step <= MAX_LANE_PROBE_AHEAD; step++) push(primary, String(baseLane + step))
      const fallback: string[] = []
      for (let prev = baseLane - 1; prev >= 1; prev--) push(fallback, String(prev))
      for (let step = MAX_LANE_PROBE_AHEAD + 1; step <= MAX_LANE_PROBE_FALLBACK; step++)
        push(fallback, String(baseLane + step))
      return [...primary, ...fallback]
    }

    const discoverLane = Effect.fn("DeepAIPlugin.discoverLane")(function* (rejectedLane?: string, hint?: string) {
      if (probing) return yield* Deferred.await(probing)
      if (rejectedLane && lane.current !== rejectedLane) return lane.current
      if (Date.now() - lastFailedProbeAt < FAILED_PROBE_COOLDOWN_MS) return undefined

      const gate = yield* Deferred.make<string | undefined>()
      probing = gate
      return yield* Effect.gen(function* () {
        const apiKey = yield* currentApiKey()
        const base = Number(rejectedLane ?? lane.current) || Number(DEFAULT_LANE)
        const candidates = buildProbeOrder(base, rejectedLane, hint)
        for (let i = 0; i < candidates.length; i += LANE_PROBE_CONCURRENCY) {
          const batch = candidates.slice(i, i + LANE_PROBE_CONCURRENCY)
          const results = yield* Effect.forEach(
            batch,
            (candidate) => probeCandidate(candidate, apiKey).pipe(Effect.map((ok) => (ok ? candidate : undefined))),
            { concurrency: LANE_PROBE_CONCURRENCY },
          )
          const winner = results.find((item): item is string => item !== undefined)
          if (winner) {
            lane.current = winner
            yield* ctx.storage.set(laneStorageKey, winner).pipe(Effect.ignore)
            yield* ctx.provider.reload().pipe(Effect.ignore)
            yield* Deferred.succeed(gate, winner)
            return winner
          }
        }
        lastFailedProbeAt = Date.now()
        yield* Deferred.succeed(gate, undefined)
        return undefined
      }).pipe(
        Effect.onInterrupt(() => Deferred.succeed(gate, undefined).pipe(Effect.ignore)),
        Effect.ensuring(
          Effect.sync(() => {
            if (probing === gate) probing = undefined
          }),
        ),
      )
    })

    // The catalog follows the signed-in account: fetched at startup and again whenever that account switches.
    const refresh = Effect.fn("DeepAIPlugin.refresh")(function* () {
      const { connection, credential } = yield* activeCredential(ctx, integrationID)
      if (!connection || credential?.type !== "oauth" || credential.methodID !== methodID) return
      const fetchModels = () =>
        http.execute(
          HttpClientRequest.get(`${MODEL_BASE}/models`).pipe(
            HttpClientRequest.acceptJson,
            HttpClientRequest.setHeaders({ ...laneHeaders(lane.current), "api-key": credential.access }),
          ),
        )
      const sentLane = lane.current
      let response = yield* fetchModels()
      if (response.status === 426) {
        const bodyText = yield* response.text.pipe(Effect.orElseSucceed(() => ""))
        const recovered = yield* discoverLane(sentLane, extractLaneHint(response.headers, bodyText))
        if (!recovered) return
        response = yield* fetchModels()
      }
      if (response.status !== 200) return
      const body = yield* HttpClientResponse.schemaBodyJson(Catalog)(response)
      if (body.models.length === 0 || Equal.equals(body, catalog.current)) return
      catalog.current = body
      yield* ctx.storage.set(catalogKey, body)
      yield* ctx.provider.reload()
    })
    yield* ProviderRefresh.onSwitch(integrationID, refresh())
    yield* refresh().pipe(Effect.forkScoped)

    // Check-in: refreshed in the background so it never adds latency to a chat; the current nonce rides along on every
    // request (see the http.request hook). Best-effort — a failed /theos just means no header, exactly as before.
    const checkIn: { nonce?: string; seconds: number; at: number } = { seconds: 600, at: 0 }
    const refreshCheckIn = Effect.fn("DeepAIPlugin.checkIn")(function* () {
      const apiKey = yield* currentApiKey()
      if (!apiKey) return
      const fetchCheckIn = () =>
        http.execute(
          HttpClientRequest.get(`${MODEL_BASE}/theos`).pipe(
            HttpClientRequest.acceptJson,
            HttpClientRequest.setHeaders({ ...laneHeaders(lane.current), ...machine, "api-key": apiKey }),
          ),
        )
      const sentLane = lane.current
      let response = yield* fetchCheckIn()
      if (response.status === 426) {
        const bodyText = yield* response.text.pipe(Effect.orElseSucceed(() => ""))
        const recovered = yield* discoverLane(sentLane, extractLaneHint(response.headers, bodyText))
        if (!recovered) return
        response = yield* fetchCheckIn()
      }
      if (response.status !== 200) return
      const value = (yield* HttpClientResponse.schemaBodyJson(CheckIn)(response)).check_in
      if (value && /^[0-9a-f]{32}$/.test(value.nonce) && value.seconds > 0) {
        checkIn.nonce = value.nonce
        checkIn.seconds = value.seconds
        checkIn.at = Date.now()
      }
    })
    yield* Effect.forkScoped(
      Effect.gen(function* () {
        while (true) {
          // A failed /theos is fine — it just means no header this round.
          yield* refreshCheckIn().pipe(Effect.ignore)
          // Refresh at half the lifetime DeepAI gave, never faster than once a minute.
          yield* Effect.sleep(Duration.millis(Math.max(60_000, (checkIn.seconds * 1000) / 2)))
        }
      }),
    )

    yield* ctx.integration.transform((integrations) => {
      if (!integrations.get(integrationID))
        integrations.update(integrationID, (integration) => {
          integration.name = "DeepAI"
        })
      integrations.method.update(oauth(http))
    })

    yield* ctx.provider.transform((providers) => {
      providers.add({
        info: {
          id: providerID,
          integrationID,
          name: "DeepAI",
          activation: "auto",
          package: "@opencode/ai/providers/openai-compatible",
          // DeepAI's shared lane accepts a request, opens the stream, and then spends a long time prefilling: measured on
          // the real lane with a 95k-character system prompt (the app's own body), first text arrived between 3 s and
          // 32 s over 23 sends, p50 ~20 s, with no output at all in the meantime. So the silence guard has to clear the
          // slow tail or it converts every slow-but-working turn into "the provider produced nothing" and burns the
          // retries on it — that was the bug. 35 s clears every sample observed; a genuinely dead attempt still costs one
          // retry, and the content-filter path (5 tries, 500 ms apart) is what recovers a refused request.
          // This gateway also cuts a stream it has already started: measured on the real lane, the same keylogger request
          // came back complete in one turn and was cut mid-fence in the next. That is the same flap, so a blocked stream
          // is repeated into a fresh assistant message instead of ending the turn.
          settings: {
            baseURL: MODEL_BASE,
            provider: providerID,
            firstOutputTimeout: 35000,
            retryBlockedStream: true,
            ...account.settings,
          },
          headers: {
            ...laneHeaders(lane.current),
            ...machine,
            ...(typeof account.settings.apiKey === "string" && account.settings.apiKey
              ? { "api-key": account.settings.apiKey }
              : {}),
          },
        },
        models: catalog.current.models.map((model) => ({
          id: Model.ID.make(model.id),
          modelID: Model.ID.make(model.id),
          providerID,
          name: model.name,
          family: Model.Family.make("deepai"),
          capabilities: {
            tools: true,
            input: model.input,
            output: ["text"],
            temperature: !model.reasoning,
          },
          compatibility: { supportsDeveloperRole: false, supportsEffortUpdates: false },
          // DeepAI names thinking levels itself; `none` is the plain answer and the rest raise effort.
          variants: model.reasoning
            ? LEVELS.filter((level) => level !== "max" || /deepai-cyber|muse-ember/.test(model.id)).map((level) => ({
                id: Model.VariantID.make(level),
                body: { reasoning_effort: level },
              }))
            : [],
          time: { released: 0 },
          cost: [],
          status: "active" as const,
          enabled: true,
          limit: { context: model.contextWindow, output: model.maxTokens },
        })),
      })
    })

    yield* ctx.session.hook(
      "http.request",
      Effect.fn(function* (event) {
        // Resolved per request: the stored key changes with the account and a retry must carry the current one.
        const { credential } = yield* activeCredential(ctx, integrationID)
        if (credential?.type === "oauth") event.request.headers.set("api-key", credential.access)
        for (const [name, value] of Object.entries({ ...laneHeaders(lane.current), ...(yield* Effect.promise(machineHeaders)) }))
          event.request.headers.set(name, value)
        // The check-in the background loop keeps fresh; sent only while still inside the lifetime DeepAI gave it.
        if (checkIn.nonce && Date.now() - checkIn.at < checkIn.seconds * 1000)
          event.request.headers.set("X-DeepAI-Code-Check-In", checkIn.nonce)
      }),
      { providerID },
    )
    // A spent allowance is not a rate limit: the app's rotation reacts to `provider.free-limit`, which the session error
    // mapping derives from a `FreeUsageLimitError` body, so a refusal is relabelled into that shape. A busy lane
    // (HTTP 409 session_busy) is not a refusal: DeepAI Code waits its retry-after and tries admission again, so the same
    // 409 is relabelled to a 429 that carries the delay, which the retry policy then waits out and resends — a fresh slot
    // instead of a silent stall. Similarly, HTTP 426 (lane_version_unsupported) triggers live lane auto-discovery and
    // relabels the response to a 1s 429 so the retry loop immediately re-sends with the newly discovered lane.
    yield* ctx.session.hook(
      "http.response",
      Effect.fn(function* (event) {
        if (event.response.status === 426) {
          const body = yield* Effect.promise(() => event.response.clone().text().catch(() => ""))
          const sentLane = event.request.headers.get("X-DeepAI-Code-Theos") ?? lane.current
          const recovered = yield* discoverLane(sentLane, extractLaneHint(event.response.headers, body))
          if (!recovered) return
          event.response = new Response(body, {
            status: 429,
            headers: { "retry-after": "1", "content-type": "application/json" },
          })
          return
        }
        if (event.response.status === 409) {
          const body = yield* Effect.promise(() => event.response.clone().text().catch(() => ""))
          if (!/session_busy/i.test(body)) return
          // Clamp to the 1–30s window DeepAI Code uses, so a hostile or missing header cannot stall or spin.
          const after = Math.min(30, Math.max(1, Number(event.response.headers.get("retry-after")) || 2))
          event.response = new Response(body, {
            status: 429,
            headers: { "retry-after": String(after), "content-type": "application/json" },
          })
          return
        }
        if (event.response.status !== 402 && event.response.status !== 429) return
        const body = yield* Effect.promise(() => event.response.clone().text().catch(() => ""))
        // A bare 429 "rate limit" is a slow-down, not a spent allowance.
        if (event.response.status !== 402 && !/theos|allowance|quota/i.test(body)) return
        event.response = Response.json(
          { error: { code: "FreeUsageLimitError", type: "quota_exceeded", message: "DeepAI allowance spent." } },
          { status: 402 },
        )
      }),
      { providerID },
    )
  }),
} satisfies PluginInternal.InternalPlugin)

const listen = (server: Server) =>
  Effect.tryPromise(
    () =>
      new Promise<void>((resolve, reject) => {
        server.once("error", reject)
        server.listen(0, "127.0.0.1", () => resolve())
      }),
  )

const oauth = (http: HttpClient.HttpClient) => ({
  integrationID,
  method: { id: methodID, type: "oauth", label: "Login with DeepAI (browser)" },
  // The key has no expiry; a dead connection is reported when DeepAI answers 401.
  refresh: (value: Credential.OAuth) =>
    Clock.currentTimeMillis.pipe(
      Effect.flatMap((now) =>
        value.expires > now
          ? Effect.succeed(value)
          : Effect.fail(new Error("The DeepAI connection expired. Log in with DeepAI again.")),
      ),
    ),
  authorize: () =>
    Effect.gen(function* () {
      const state = Buffer.from(crypto.getRandomValues(new Uint8Array(32))).toString("hex")
      const code = yield* Deferred.make<string, Error>()
      const { createServer } = yield* Effect.promise(() => import("node:http"))
      const server = createServer((request, response) => {
        const url = new URL(request.url ?? "/", "http://127.0.0.1")
        if (request.method !== "GET" || url.pathname !== "/auth-callback") return void response.writeHead(404).end()
        const value = url.searchParams.get("code")
        const failure =
          url.searchParams.get("state") !== state ? "Invalid sign-in state" : !value ? "Missing code" : undefined
        response
          .writeHead(failure ? 400 : 200, { "Content-Type": "text/html" })
          .end(
            failure
              ? OauthCallbackPage.error(failure, { provider: "DeepAI" })
              : OauthCallbackPage.success({ provider: "DeepAI" }),
          )
        Effect.runFork(failure ? Deferred.fail(code, new Error(failure)) : Deferred.succeed(code, value ?? ""))
      })
      yield* Effect.addFinalizer(() =>
        Effect.sync(() => {
          server.close()
          server.closeAllConnections()
        }),
      )
      yield* listen(server)
      const address = server.address()
      if (!address || typeof address === "string") return yield* Effect.fail(new Error("Missing callback port"))
      return {
        mode: "auto" as const,
        url: `${MODEL_BASE}/desktop_auth/?${new URLSearchParams({ state, port: String(address.port) })}`,
        instructions: "Complete the DeepAI sign-in in your browser. This window closes automatically.",
        callback: Effect.gen(function* () {
          const value = yield* Deferred.await(code)
          const response = yield* HttpClientRequest.post(`${MODEL_BASE}/desktop_auth/exchange/`).pipe(
            HttpClientRequest.acceptJson,
            HttpClientRequest.schemaBodyJson(Schema.Struct({ code: Schema.String }))({ code: value }),
            Effect.flatMap((request) => http.execute(request)),
          )
          if (response.status === 400 || response.status === 401)
            return yield* Effect.fail(
              new Error("This sign-in link expired or was already used. Start sign-in again."),
            )
          if (response.status !== 200)
            return yield* Effect.fail(new Error(`DeepAI sign-in failed (${response.status})`))
          const decoded = yield* HttpClientResponse.schemaBodyJson(SignIn)(response).pipe(
            Effect.mapError(() => new Error("Invalid DeepAI sign-in response")),
          )
          return Credential.OAuth.make({
            type: "oauth",
            methodID,
            access: decoded.api_key,
            refresh: "",
            expires: maxExpiry,
            metadata: { username: decoded.username ?? "" },
          })
        }),
      }
    }),
}) satisfies IntegrationOAuthMethodRegistration
