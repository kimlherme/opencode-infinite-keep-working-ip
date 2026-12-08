import { expect, test } from "bun:test"
import { fixConnection } from "./infinite-doctor"
import type { Platform } from "@/runtime/platform/platform"

type Infinite = NonNullable<Platform["infinite"]>

// A computer described by what it has. setMode answers ok only for the modes in `works`; "AUTO" stands for the
// engine's ordered search and lands on `autoPicks`. Every setMode call is recorded.
function computer(input: { mode?: string; autoRoute?: boolean; works: string[]; autoPicks?: string; direct?: boolean }) {
  const tried: string[] = []
  let mode = input.mode ?? "NONE"
  const infinite = {
    getMode: async () => mode,
    checkIp: async () => (input.direct ? { ok: true, ip: "1.1.1.1", message: "" } : { ok: false, message: "down" }),
    getOptions: async () => ({ autoRoute: input.autoRoute ?? false }),
    setMode: async (next: string) => {
      tried.push(next)
      if (next === "AUTO") {
        mode = input.autoPicks ?? "NONE"
        return { ok: true, message: "ok", ip: "9.9.9.9" }
      }
      if (!input.works.includes(next)) return { ok: false, message: "no" }
      mode = next
      return { ok: true, message: "ok", ip: "9.9.9.9" }
    },
  } as unknown as Infinite
  return { infinite, tried }
}

test("an already working connection is left alone", async () => {
  const pc = computer({ mode: "WARP", direct: true, works: [] })
  const outcome = await fixConnection(pc.infinite, () => undefined)
  expect(outcome).toMatchObject({ ok: true, mode: "WARP", ip: "1.1.1.1" })
  expect(pc.tried).toEqual([])
})

test("Fix connection runs Auto, the engine's search, and reports the route it found", async () => {
  const pc = computer({ mode: "TOR", works: [], autoPicks: "PSIPHON" })
  const outcome = await fixConnection(pc.infinite, () => undefined, true)
  expect(outcome).toMatchObject({ ok: true, mode: "PSIPHON" })
  expect(pc.tried).toEqual(["AUTO"])
})

test("a background repair never swaps a mode picked by name", async () => {
  const pc = computer({ mode: "TOR", works: [] })
  const outcome = await fixConnection(pc.infinite, () => undefined, false, true)
  expect(outcome).toMatchObject({ ok: false, mode: "TOR" })
  expect(pc.tried).toEqual(["TOR"])
})

test("a background repair under Auto lets Auto pick again", async () => {
  const pc = computer({ mode: "WARP", autoRoute: true, works: [], autoPicks: "TOR" })
  const outcome = await fixConnection(pc.infinite, () => undefined, false, true)
  expect(outcome).toMatchObject({ ok: true, mode: "TOR" })
  expect(pc.tried).toEqual(["AUTO"])
})

test("a busy app is reported once, as busy", async () => {
  const pc = computer({ mode: "TOR", works: [] })
  pc.infinite.setMode = (async () => ({ ok: false, message: "Another action is still running: New IP." })) as Infinite["setMode"]
  const outcome = await fixConnection(pc.infinite, () => undefined, false, true)
  expect(outcome.ok).toBe(false)
  expect(outcome.message).toContain("Something is already running (New IP)")
})
