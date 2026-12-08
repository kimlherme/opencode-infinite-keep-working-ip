import { expect, mock, test } from "bun:test"

// infinite.ts reads Electron's paths at import; the limit parser under test needs none of it.
// The mock also sets `default`: bun applies a module mock to the whole test run, so other files that import electron's default would break.
const electron = { app: { getPath: () => ".", once: () => undefined } }
mock.module("electron", () => ({ ...electron, default: electron }))

const { decide, findTrailingBarrenResumeId, forceUnlock, limitRetry, limitSession, lock, lockHolder } =
  await import("./infinite")

const idle = { now: 100_000, last: 0, streak: 0, locked: false, pending: false }

test("a limit rotates at once when nothing is running", () => {
  expect(decide(idle)).toEqual({ run: true })
})

test("a chat that arrives during a rotation or inside the 3 s window is retried, never dropped", () => {
  expect(decide({ ...idle, locked: true, pending: true })).toEqual({ run: false, retryMs: 2_000 })
  expect(decide({ ...idle, locked: true })).toEqual({ run: false, retryMs: undefined })
  expect(decide({ ...idle, last: 99_000, pending: true })).toEqual({ run: false, retryMs: 2_000 })
  expect(decide({ ...idle, last: 99_000 })).toEqual({ run: false, retryMs: undefined })
})

test("ten rotations in a row pause, and waiting chats come back after 3 minutes", () => {
  expect(decide({ ...idle, streak: 10, pending: true })).toEqual({ run: false, pause: true, retryMs: 180_000 })
  expect(decide({ ...idle, streak: 9 })).toEqual({ run: true })
})

const block = (event: unknown) => `event: message\ndata: ${JSON.stringify(event)}`
const failed = (type: string, created = Date.now()) => ({
  type: "session.step.failed",
  created,
  data: { sessionID: "ses_1", error: { type, message: "x" } },
})

test("only the free limit of a fresh event asks for a rotation", () => {
  expect(limitSession(block(failed("provider.free-limit")))).toBe("ses_1")
  // No false alarms: other provider errors, replayed events, other event types and text that only mentions a limit.
  for (const type of ["provider.rate-limit", "provider.go-limit", "provider.quota", "provider.transport", "provider.auth"])
    expect(limitSession(block(failed(type)))).toBeUndefined()
  expect(limitSession(block(failed("provider.free-limit", Date.now() - 120_000)))).toBeUndefined()
  expect(limitSession(block({ ...failed("provider.free-limit"), type: "session.step.finished" }))).toBeUndefined()
  expect(limitSession(block({ type: "message.part", data: { text: "Free usage limit reached. provider.free-limit" } }))).toBeUndefined()
  expect(limitSession("data: not json")).toBeUndefined()
})

// The chat retrying a spent free allowance asks only for a new IP; a failed step is still the "continue" path.
test("a retry scheduled for the free limit asks for an IP change, nothing else does", () => {
  const retry = (type: string, created = Date.now()) => ({ ...failed(type, created), type: "session.retry.scheduled" })
  expect(limitRetry(block(retry("provider.free-limit")))).toBe(true)
  expect(limitRetry(block(retry("provider.transport")))).toBe(false)
  expect(limitRetry(block(retry("provider.free-limit", Date.now() - 120_000)))).toBe(false)
  expect(limitRetry(block(failed("provider.free-limit")))).toBe(false)
  expect(limitSession(block(retry("provider.free-limit")))).toBeUndefined()
  expect(limitRetry("data: not json")).toBe(false)
})

test("a held lock reports what holds it and frees on release", () => {
  const release = lock("changing the IP")
  expect(release).toBeFunction()
  expect(lockHolder()).toStartWith("changing the IP (")
  // A second action is refused while the first holds it.
  expect(lock("switching to WARP")).toBeUndefined()

  release?.()
  expect(lockHolder()).toBe("")
  // Releasing twice must not free a lock somebody else already took.
  const next = lock("resetting the limit")
  release?.()
  expect(lockHolder()).toStartWith("resetting the limit")
  next?.()
  expect(lockHolder()).toBe("")
})

test("Stop frees the lock and the old release cannot free the next action", () => {
  const release = lock("changing the IP")
  expect(forceUnlock()).toStartWith("changing the IP (")
  expect(lockHolder()).toBe("")
  // The interrupted action finishes later; its release must not clear the action the user started after Stop.
  const next = lock("switching to TOR")
  release?.()
  expect(lockHolder()).toStartWith("switching to TOR")
  next?.()
  expect(lockHolder()).toBe("")
})

test("a lock older than its limit is taken over instead of blocking the app", () => {
  const release = lock("changing the IP")
  const real = Date.now
  // The holder never finished: after the four-minute action timeout and a margin, the next click must still work.
  Date.now = () => real() + 330_000
  try {
    const taken = lock("switching to TOR")
    expect(taken).toBeFunction()
    expect(lockHolder()).toStartWith("switching to TOR")
    taken?.()
  } finally {
    Date.now = real
    release?.()
  }
})

test("findTrailingBarrenResumeId reverts only barren continue/auto-resume retries without touching completed turns", () => {
  expect(
    findTrailingBarrenResumeId([
      { id: "u1", type: "user", text: "audit codebase" },
      {
        id: "a1",
        type: "assistant",
        content: [{ type: "reasoning", text: "thinking" }, { type: "tool", name: "read" }],
        tokens: { input: 1000, output: 120 },
      },
      { id: "i1", type: "idle", outcome: "succeeded" },
    ]),
  ).toBeUndefined()

  expect(
    findTrailingBarrenResumeId([
      { id: "a1", type: "assistant", content: [{ type: "text", text: "ok" }], tokens: { output: 20 } },
      { id: "s1", type: "synthetic", text: "auto", metadata: { autoResume: true } },
      { id: "a2", type: "assistant", content: [{ type: "text", text: "partial" }], tokens: { output: 5 }, error: {} },
      { id: "i1", type: "idle", outcome: "failed" },
    ]),
  ).toBeUndefined()

  expect(
    findTrailingBarrenResumeId([
      { id: "c1", type: "user", text: "continue" },
      { id: "a2", type: "assistant", content: [{ type: "tool", name: "bash" }] },
      { id: "i1", type: "idle", outcome: "failed" },
    ]),
  ).toBeUndefined()

  expect(
    findTrailingBarrenResumeId([
      { id: "a1", type: "assistant", content: [{ type: "text", text: "done" }], tokens: { output: 50 } },
      { id: "i1", type: "idle", outcome: "succeeded" },
      { id: "s1", type: "synthetic", text: "resume", metadata: { autoResume: true } },
      { id: "a2", type: "assistant", content: [], error: { type: "provider.free-limit" } },
      { id: "c2", type: "user", text: "continue" },
      { id: "a3", type: "assistant", content: [], retry: { attempt: 1 } },
      { id: "i2", type: "idle", outcome: "failed" },
    ]),
  ).toBe("s1")

  expect(
    findTrailingBarrenResumeId([
      { id: "s0", type: "synthetic", text: "tool completion notification" },
      { id: "a1", type: "assistant", content: [], error: {} },
    ]),
  ).toBeUndefined()

  expect(
    findTrailingBarrenResumeId([
      { id: "u1", type: "user", text: "continue refactoring auth.ts" },
      { id: "a1", type: "assistant", content: [], error: {} },
    ]),
  ).toBeUndefined()
})

test("findTrailingBarrenResumeId never reverts from a user prompt and walks past nothing that is still streaming", () => {
  // A user-typed "continue" that failed is the user's own turn; reverting it would delete what they wrote.
  expect(
    findTrailingBarrenResumeId([
      { id: "c1", type: "user", text: "continue" },
      { id: "a2", type: "assistant", content: [], error: { type: "provider.free-limit" } },
      { id: "i1", type: "idle", outcome: "failed" },
    ]),
  ).toBeUndefined()

  // No finish and no error means the turn is still streaming: it must not be reverted under the model.
  expect(
    findTrailingBarrenResumeId([
      { id: "s1", type: "synthetic", text: "auto", metadata: { autoResume: true } },
      { id: "a2", type: "assistant", content: [] },
    ]),
  ).toBeUndefined()
})
