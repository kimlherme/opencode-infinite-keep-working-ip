export * as SessionRunnerRetry from "./retry.js"

import { AIError } from "@opencode/ai/effect"
import { Agent } from "@opencode/schema/agent"
import { Model } from "@opencode/schema/model"
import { Provider } from "@opencode/schema/provider"
import { SessionError } from "@opencode/schema/session-error"
import { Clock, Duration, Effect } from "effect"
import { Bus } from "../../bus.js"
import { ModelRetry } from "../../model-retry.js"
import type { PluginHooks } from "../../plugin/hooks.js"
import { SessionEvent } from "../event.js"
import { SessionMessage } from "../message.js"
import { SessionSchema } from "../schema.js"

// OpenCode Infinite: opt-in free-limit fallback. `OPENCODE_INFINITE_FREE_FALLBACK=<providerID>/<modelID>`
// (for example `deepseek/deepseek-chat`): when the free allowance runs out, the step retries once on that
// provider/model instead of ending, so the chat continues without an IP rotation. The named model must be
// in the catalog with a credential; when it is not, SessionContext.load falls back to the session model.
const freeFallbackSpec = process.env.OPENCODE_INFINITE_FREE_FALLBACK?.trim() ?? ""

/** The model `spec` (`<providerID>/<modelID>`) names, unless it is the model already in use. */
export const freeFallbackModel = (spec: string, current: Model.Ref): Model.Ref | undefined => {
  const index = spec.indexOf("/")
  if (index <= 0 || index === spec.length - 1) return undefined
  const providerID = spec.slice(0, index).trim()
  const id = spec.slice(index + 1).trim()
  if (!providerID || !id) return undefined
  const ref = Model.Ref.make({ providerID: Provider.ID.make(providerID), id: Model.ID.make(id) })
  return ref.providerID === current.providerID && ref.id === current.id ? undefined : ref
}

/** The daily free allowance of OpenCode Zen ran out (see toSessionError). */
export const isFreeLimit = (error: AIError) =>
  error.reason._tag === "QuotaExceeded" && error.reason.body?.includes("FreeUsageLimitError") === true

export const isRetryable = (error: AIError) =>
  error.reason._tag !== "QuotaExceeded" && error.isRetryable
interface Input {
  readonly cause: AIError
  readonly error: SessionError.Error
  readonly agent: Agent.ID
  readonly model: Model.Ref
  readonly hook: (event: PluginHooks.Domains["session"]["retry"]) => Effect.Effect<void>
  readonly retry: boolean
}

export interface Decision {
  readonly retry: true
  readonly attempt: number
  readonly delay: number
  /** Free-limit fallback only: the model the retry reloads on instead of the session model. */
  readonly model?: Model.Ref
}

export const policy = (sessionID: SessionSchema.ID, fallbackSpec: string = freeFallbackSpec) =>
  Effect.gen(function* () {
    const decide = yield* ModelRetry.policy
    // One fallback per step: if the fallback model also runs out, the step ends on its error
    // instead of hopping providers in a loop. This controller lives for one runStep call.
    let fallbackUsed = false
    return (input: Input) =>
      Effect.gen(function* () {
        const fallback = fallbackUsed
          ? undefined
          : isFreeLimit(input.cause)
            ? freeFallbackModel(fallbackSpec, input.model)
            : undefined
        // An exhausted quota is never retried on the same model — waiting or resending cannot fix
        // it, and the engine's IP rotation owns that path. The fallback above is the one exception:
        // it goes to a different provider, so it is not a same-model retry.
        if (input.cause.reason._tag === "QuotaExceeded" && !fallback) return { retry: false as const }
        const next = yield* decide(input)
        if (!next && !fallback) return { retry: false as const }
        const event: PluginHooks.Domains["session"]["retry"] = {
          sessionID,
          agent: input.agent,
          model: input.model,
          error: input.error,
          attempt: next?.attempt ?? 2,
          decision: next?.retry
            ? { retry: true, delay: next.delay }
            : fallback
              ? { retry: true, delay: 0 }
              : { retry: false },
        }
        yield* input.hook(event)
        if (!event.decision.retry) return event.decision
        const normalized =
          Number.isFinite(event.decision.delay) && event.decision.delay >= 0
            ? Math.ceil(event.decision.delay)
            : (next?.delay ?? 0)
        if (fallback) fallbackUsed = true
        return {
          retry: true as const,
          attempt: next?.attempt ?? 2,
          delay: normalized,
          ...(fallback ? { model: fallback } : {}),
        }
      })
  })

export const make = (bus: Bus.Interface, sessionID: SessionSchema.ID) =>
  Effect.gen(function* () {
    const decide = yield* policy(sessionID)
    const wait = (input: {
      readonly decision: Decision
      readonly assistantMessageID: SessionMessage.ID
      readonly error: SessionError.Error
    }) =>
      Effect.gen(function* () {
        const scheduled = yield* Clock.currentTimeMillis
        yield* bus.publish(SessionEvent.RetryScheduled, {
          sessionID,
          assistantMessageID: input.assistantMessageID,
          attempt: input.decision.attempt,
          at: scheduled + input.decision.delay,
          error: input.error,
        })
        const remaining = Math.max(0, scheduled + input.decision.delay - (yield* Clock.currentTimeMillis))
        yield* Effect.sleep(Duration.millis(remaining))
      })
    return { decide, wait }
  })
