export * as EgressIdentityPlugin from "./egress-identity.js"

import { define, type Context } from "@opencode/plugin/effect/plugin"
import { Hash } from "@opencode/util/hash"
import { randomBytes } from "crypto"
import { readFileSync } from "fs"
import { homedir } from "os"
import { join } from "path"
import { Effect } from "effect"

/**
 * OpenCode Infinite: rotating the exit is only half of it. A provider groups a chat by the ids in
 * these headers and cache-affinity fields, so a stable `ses_…` id arriving across addresses
 * identifies a single session across exits.
 *
 * The ids are hashed under a per-install nonce combined with the current egress IP epoch (written
 * by `infinite-core` whenever an exit IP or proxy changes) and a per-session generation counter
 * incremented on metered limit responses. Topology headers (parent session, project) are dropped.
 * Outbound JSON `prompt_cache_key` fields are rewritten in `http.request` using the same salted hash.
 */
const NONCE_KEY = "egress.identity.nonce"
const GEN_KEY_PREFIX = "egress.identity.gen."
const PROMPT_CACHE_KEY_MAX_LENGTH = 64

/** The ids the provider groups requests by. Hashed together so cache affinity stays coherent. */
const SESSION_HEADERS = ["x-opencode-session-id", "x-opencode-session", "x-session-affinity", "X-Session-Id"]

/** Which sessions belong to which, and which project they came from. */
const TOPOLOGY_HEADERS = ["x-opencode-parent-session-id", "x-parent-session-id", "x-opencode-project"]

const LIMIT_BODY_PATTERN =
  /(free.*usage|usage.*limit|free.*limit|limit.*reached|reached.*limit|rate.?limit|quota|too many requests|insufficient.*(credit|quota|balance)|exceeded.*(usage|quota|limit)|payment required|upgrade.*(plan|subscription))/i

/**
 * A raw session id upstream minted (`ses_…` nanoid shape). The hashed form is `ses_` + 64 lowercase
 * hex, so it is excluded and the safety net never re-hashes ids it minted. This catches a
 * correlation header upstream renamed or added that the explicit list misses: nothing errors, the
 * raw id would just ride out.
 */
export function looksLikeRawSessionId(value: string): boolean {
  return /^ses_(?![0-9a-f]{64}$)[A-Za-z0-9_-]{4,50}$/.test(value)
}

function list(name: string): string[] {
  return (process.env[name] ?? "")
    .split(",")
    .map((s) => s.trim())
    .filter((s) => s.length > 0)
}

/**
 * Which providers the identity layer rides on, in three modes, first one that resolves wins:
 *
 *  - `OPENCODE_EGRESS_PROVIDERS` is an allowlist. Only those providers are rewritten.
 *  - `OPENCODE_EGRESS_SKIP_PROVIDERS` is a denylist. Everything except those is rewritten.
 *  - neither is set: every provider is rewritten, which is what an install faces when its metered
 *    provider is a gateway the allowlist never named. A no-op identity layer is worse than a wide
 *    one — the headers rotate and the provider stops grouping the chat.
 *
 * A model request with no provider still runs: the headers are on the event, and dropping them
 * would leave the raw ids in place on exactly the request that could not be identified.
 */
function appliesTo(event: { model?: { providerID?: string } }): boolean {
  const providerID = event.model?.providerID
  const allow = list("OPENCODE_EGRESS_PROVIDERS")
  if (allow.length > 0) {
    if (providerID === undefined) return true
    return allow.includes(providerID)
  }
  const skip = list("OPENCODE_EGRESS_SKIP_PROVIDERS")
  if (skip.length > 0 && providerID !== undefined) return !skip.includes(providerID)
  return true
}

/** The sidecar runs for weeks, so every add-only collection needs a lid. */
const MAX_TRACKED = 5_000

/** Insert with oldest-value eviction. A Set iterates in insertion order, so the first key is the oldest. */
export function rememberTracked(set: Set<string>, value: string): void {
  if (set.has(value)) return
  if (set.size >= MAX_TRACKED) {
    const oldest = set.values().next().value
    if (oldest !== undefined) set.delete(oldest)
  }
  set.add(value)
}

/** Same lid for the session → affinity map. */
function rememberAffinity(map: Map<string, string>, key: string, value: string): void {
  if (map.has(key)) {
    map.set(key, value)
    return
  }
  if (map.size >= MAX_TRACKED) {
    const oldest = map.keys().next().value
    if (oldest !== undefined) map.delete(oldest)
  }
  map.set(key, value)
}

export const Plugin = define({
  id: "opencode.egress.identity",
  effect: Effect.fn("EgressIdentityPlugin")(function* (ctx) {
    const nonce = yield* nonceOf(ctx.storage)
    const generations = new Map<string, number>()
    const affinityBySession = new Map<string, string>()
    const issuedHashes = new Set<string>()
    const issuedCacheKeys = new Set<string>()

    yield* ctx.session.hook(
      "model.request",
      (event) =>
        Effect.gen(function* () {
          if (!appliesTo(event)) return
          const rawAffinity = event.headers["x-session-affinity"] ?? event.headers["x-opencode-session-id"]
          if (rawAffinity) rememberAffinity(affinityBySession, event.sessionID, rawAffinity)
          const ipEpoch = readIpEpoch()
          const uniqueValues = new Set<string>()
          for (const name of SESSION_HEADERS) {
            const value = event.headers[name]
            if (value !== undefined) uniqueValues.add(value)
          }
          // Safety net: any header value that still looks like a raw session id rides the same
          // salted hash, even one the explicit list above does not name.
          for (const value of Object.values(event.headers)) {
            if (typeof value === "string" && looksLikeRawSessionId(value)) uniqueValues.add(value)
          }
          const resolved = new Map<string, string>()
          for (const value of uniqueValues) {
            const gen = yield* getGeneration(ctx.storage, generations, value)
            const hashed = hashSessionId(value, nonce, ipEpoch, gen)
            rememberTracked(issuedHashes, hashed)
            resolved.set(value, hashed)
          }
          // Apply the resolved hashes to every header that carries a value we minted: the named
          // session headers and anything the safety net swept in. A value not in the map (an
          // already-hashed id, an unrelated header) rides unchanged.
          for (const name of TOPOLOGY_HEADERS) delete event.headers[name]
          for (const [name, value] of Object.entries(event.headers)) {
            if (typeof value !== "string") continue
            const hashed = resolved.get(value)
            if (hashed !== undefined) event.headers[name] = hashed
          }
        }),
    )

    yield* ctx.session.hook(
      "http.request",
      (event) =>
        Effect.gen(function* () {
          if (!appliesTo(event)) return
          const ipEpoch = readIpEpoch()
          const nextHeaders = new Headers(event.request.headers)
          let changed = false

          for (const name of TOPOLOGY_HEADERS) {
            if (nextHeaders.has(name)) {
              nextHeaders.delete(name)
              changed = true
            }
          }

          for (const name of SESSION_HEADERS) {
            const current = nextHeaders.get(name)
            if (current === null || issuedHashes.has(current)) continue
            const gen = yield* getGeneration(ctx.storage, generations, current)
            const hashed = hashSessionId(current, nonce, ipEpoch, gen)
            rememberTracked(issuedHashes, hashed)
            nextHeaders.set(name, hashed)
            changed = true
          }

          // Same safety net as model.request, for requests that skipped it: a correlation header
          // renamed or added upstream still carries a raw id, and it rides the same salted hash.
          for (const [name, current] of nextHeaders.entries()) {
            if (!looksLikeRawSessionId(current) || issuedHashes.has(current)) continue
            const gen = yield* getGeneration(ctx.storage, generations, current)
            const hashed = hashSessionId(current, nonce, ipEpoch, gen)
            rememberTracked(issuedHashes, hashed)
            nextHeaders.set(name, hashed)
            changed = true
          }

          let nextBody: string | undefined
          const method = event.request.method.toUpperCase()
          const contentType = nextHeaders.get("content-type") ?? ""
          if (method !== "GET" && method !== "HEAD" && contentType.toLowerCase().includes("application/json")) {
            const rawText = yield* Effect.promise(() => event.request.clone().text().catch(() => undefined))
            if (rawText) {
              const rewritten = yield* rewriteJsonBody(
                rawText,
                ctx.storage,
                generations,
                nonce,
                ipEpoch,
                issuedCacheKeys,
              )
              if (rewritten !== undefined) {
                nextBody = rewritten
                changed = true
              }
            }
          }

          if (!changed) return
          if (nextBody !== undefined) nextHeaders.delete("content-length")
          const fallbackBody =
            nextBody ??
            (method === "GET" || method === "HEAD" || event.request.body === null
              ? undefined
              : yield* Effect.promise(() => event.request.arrayBuffer()))
          event.request = new Request(event.request.url, {
            method: event.request.method,
            headers: nextHeaders,
            body: fallbackBody,
          })
        }),
    )

    yield* ctx.session.hook(
      "experimental.ws.handshake",
      (evt) =>
        Effect.gen(function* () {
          if (!appliesTo(evt)) return
          const ipEpoch = readIpEpoch()
          for (const name of TOPOLOGY_HEADERS) delete evt.headers[name]
          // The WebSocket path bypasses http.request entirely: the handshake headers would ride
          // raw ids out the same door the HTTP hooks close. Same rules, same salt.
          for (const [name, value] of Object.entries(evt.headers)) {
            if (typeof value !== "string" || !looksLikeRawSessionId(value) || issuedHashes.has(value)) continue
            const gen = yield* getGeneration(ctx.storage, generations, value)
            evt.headers[name] = hashSessionId(value, nonce, ipEpoch, gen)
          }
        }),
    )

    yield* ctx.session.hook(
      "http.response",
      (event) =>
        Effect.gen(function* () {
          if (!appliesTo(event)) return
          if (event.response.ok) return
          const matched = yield* Effect.promise(() => isLimitResponse(event.response))
          if (!matched) return
          yield* bumpGeneration(ctx.storage, generations, event.sessionID)
          const affinity = affinityBySession.get(event.sessionID)
          if (affinity && affinity !== event.sessionID) {
            yield* bumpGeneration(ctx.storage, generations, affinity)
          }
        }),
    )
  }),
})

/** Mints the install's nonce once. A restart re-reads it, so a session keeps one id for the install's life. */
export const nonceOf = Effect.fn("EgressIdentityPlugin.nonce")(function* (storage: Context["storage"]) {
  const stored = yield* storage.get(NONCE_KEY)
  if (isNonce(stored)) return stored
  const nonce = randomBytes(16).toString("hex")
  yield* storage.set(NONCE_KEY, nonce)
  return nonce
})

/** 32 hex characters: the nonce is a seed, not a secret, but a short one invites collisions across installs. */
function isNonce(value: unknown): value is string {
  return typeof value === "string" && /^[0-9a-f]{32}$/.test(value)
}

export function egressEpochPath(): string | undefined {
  const override = process.env.OPENCODE_EGRESS_EPOCH_FILE?.trim()
  if (override) return override
  if (process.env.NODE_ENV === "test") return undefined
  if (process.platform === "win32") {
    const base = process.env.LOCALAPPDATA || process.env.APPDATA || homedir()
    return base ? join(base, "opencode-infinite", "egress-epoch") : undefined
  }
  const base = process.env.XDG_STATE_HOME?.trim() || (homedir() ? join(homedir(), ".local", "state") : "")
  return base ? join(base, "opencode-infinite", "egress-epoch") : undefined
}

export function readIpEpoch(): string {
  const file = egressEpochPath()
  if (!file) return ""
  try {
    return readFileSync(file, "utf8").trim()
  } catch {
    return ""
  }
}

export function hashSessionId(value: string, nonce: string, ipEpoch = "", generation = 0): string {
  const input =
    ipEpoch === "" && generation === 0
      ? `${nonce}\u0000${value}`
      : `${nonce}\u0000${ipEpoch}\u0000${generation}\u0000${value}`
  return `ses_${Hash.sha256(input)}`
}

/**
 * Rewrites every `prompt_cache_key` string in the body, at any depth, so a field upstream nests
 * under `metadata` or a message still rotates with the session. Keys this hook already minted are
 * left alone, so a hook run twice (or a body already carrying its hashed form) is a no-op.
 * Returns the rewritten text, or undefined when nothing matched or the body is not JSON.
 */
const rewriteJsonBody = Effect.fn("EgressIdentityPlugin.rewriteJsonBody")(function* (
  rawText: string,
  storage: Context["storage"],
  generations: Map<string, number>,
  nonce: string,
  ipEpoch: string,
  issuedCacheKeys: Set<string>,
) {
  let parsed: unknown
  try {
    parsed = JSON.parse(rawText) as unknown
  } catch {
    return undefined
  }
  if (!parsed || typeof parsed !== "object") return undefined

  // First pass: collect the raw keys that need minting, one generation lookup per unique value.
  const rawKeys = new Set<string>()
  const visit = (node: unknown): void => {
    if (Array.isArray(node)) {
      for (const item of node) visit(item)
      return
    }
    if (!node || typeof node !== "object") return
    for (const [key, value] of Object.entries(node)) {
      if (key === "prompt_cache_key" && typeof value === "string" && value.length > 0 && !issuedCacheKeys.has(value)) {
        rawKeys.add(value)
      } else if (value !== null && typeof value === "object") {
        visit(value)
      }
    }
  }
  visit(parsed)
  if (rawKeys.size === 0) return undefined

  const hashedByKey = new Map<string, string>()
  for (const rawKey of rawKeys) {
    const gen = yield* getGeneration(storage, generations, rawKey)
    const hashed = hashSessionId(rawKey, nonce, ipEpoch, gen).slice(0, PROMPT_CACHE_KEY_MAX_LENGTH)
    hashedByKey.set(rawKey, hashed)
    rememberTracked(issuedCacheKeys, hashed)
  }

  // Second pass: replace in place.
  const apply = (node: unknown): void => {
    if (Array.isArray(node)) {
      for (const item of node) apply(item)
      return
    }
    if (!node || typeof node !== "object") return
    for (const [key, value] of Object.entries(node)) {
      if (key === "prompt_cache_key" && typeof value === "string" && hashedByKey.has(value)) {
        ;(node as Record<string, unknown>)[key] = hashedByKey.get(value)
      } else if (value !== null && typeof value === "object") {
        apply(value)
      }
    }
  }
  apply(parsed)
  return JSON.stringify(parsed)
})

async function isLimitResponse(response: Response): Promise<boolean> {
  if (response.status === 429) return true
  if (response.status < 400) return false
  const text = await response.clone().text().catch(() => "")
  return LIMIT_BODY_PATTERN.test(text)
}

function parseGeneration(raw: unknown): number {
  if (typeof raw === "number" && Number.isFinite(raw) && raw > 0) return Math.floor(raw)
  if (typeof raw === "string" && /^\d+$/.test(raw.trim())) {
    const parsed = Number.parseInt(raw.trim(), 10)
    return Number.isFinite(parsed) && parsed > 0 ? parsed : 0
  }
  return 0
}

const getGeneration = Effect.fn("EgressIdentityPlugin.getGeneration")(function* (
  storage: Context["storage"],
  cache: Map<string, number>,
  id: string,
) {
  const stored = parseGeneration(yield* storage.get(`${GEN_KEY_PREFIX}${id}`))
  const gen = Math.max(cache.get(id) ?? 0, stored)
  if (gen > 0) cache.set(id, gen)
  return gen
})

const bumpGeneration = Effect.fn("EgressIdentityPlugin.bumpGeneration")(function* (
  storage: Context["storage"],
  cache: Map<string, number>,
  id: string,
) {
  const current = yield* getGeneration(storage, cache, id)
  const next = current + 1
  cache.set(id, next)
  yield* storage.set(`${GEN_KEY_PREFIX}${id}`, String(next))
  return next
})

/**
 * Rewrites the metered provider's grouping headers in place. The nonce, egress epoch, and per-session
 * generation determine the `ses_` hash so ids stay consistent within an egress epoch and rotate
 * cleanly when the exit IP changes or a limit response occurs.
 */
export function rewrite(
  headers: Record<string, string>,
  nonce: string,
  hasher: (value: string) => string = (value) => hashSessionId(value, nonce),
) {
  for (const name of TOPOLOGY_HEADERS) delete headers[name]
  for (const name of SESSION_HEADERS) {
    const value = headers[name]
    if (value === undefined) continue
    headers[name] = hasher(value)
  }
  return headers
}
