import { describe, expect, test } from "bun:test"
import { DatabaseSync } from "node:sqlite"
import { mkdtempSync, rmSync } from "node:fs"
import os from "node:os"
import path from "node:path"
import { createTokenTracker, parseSseUsage } from "./tokens"

function tmpDir() {
  return mkdtempSync(path.join(os.tmpdir(), "oc-tokens-"))
}

describe("parseSseUsage", () => {
  test("extracts cumulative session.usage.updated tokens", () => {
    const block =
      'event: message\ndata: {"type":"session.usage.updated","data":{"sessionID":"ses_1","cost":0,"tokens":{"input":100,"output":25,"reasoning":10,"cache":{"read":400,"write":5}}}}\n\n'
    const parsed = parseSseUsage(block)
    expect(parsed).toEqual({
      sessionID: "ses_1",
      tokens: { input: 100, output: 25, reasoning: 10, cacheRead: 400, cacheWrite: 5, total: 540 },
    })
  })

  test("ignores unrelated or malformed blocks", () => {
    expect(parseSseUsage('data: {"type":"session.step.ended","data":{}}')).toBeUndefined()
    expect(parseSseUsage("data: {broken")).toBeUndefined()
  })
})

describe("createTokenTracker", () => {
  test("tracks all-time total persistently and isolates per-IP buckets when IP rotates", async () => {
    const dir = tmpDir()
    try {
      const storeFile = path.join(dir, "infinite-tokens.json")
      let activeIp = "10.0.0.1"
      const tracker = createTokenTracker({
        file: () => storeFile,
        getKnownIp: () => activeIp,
        saveDebounceMs: 0,
      })

      await tracker.recordSessionUsage("s1", { input: 100, output: 50, cache: { read: 200, write: 0 } })
      await tracker.recordSessionUsage("s1", { input: 150, output: 80, cache: { read: 300, write: 10 } })

      // Second update is cumulative for s1, so delta is (50, 30, 0, 100, 10) -> total 540
      let stats = tracker.getStats()
      expect(stats.allTime.total).toBe(540)
      expect(stats.ip).toBe("10.0.0.1")
      expect(stats.ipTokens.total).toBe(540)

      // Switching IP starts a separate bucket for the new IP while keeping allTime
      activeIp = "10.0.0.2"
      stats = tracker.getStats()
      expect(stats.allTime.total).toBe(540)
      expect(stats.ip).toBe("10.0.0.2")
      expect(stats.ipTokens.total).toBe(0)

      await tracker.recordSessionUsage("s1", { input: 200, output: 100, cache: { read: 500, write: 10 } })
      stats = tracker.getStats()
      expect(stats.allTime.total).toBe(810)
      expect(stats.ipTokens.total).toBe(270)

      // Returning to previous IP restores that IP's own stored counter
      activeIp = "10.0.0.1"
      await tracker.flush()

      const reloaded = createTokenTracker({
        file: () => storeFile,
        getKnownIp: () => activeIp,
        saveDebounceMs: 0,
      })
      const persistedStats = reloaded.getStats()
      expect(persistedStats.allTime.total).toBe(810)
      expect(persistedStats.ipTokens.total).toBe(540)
      expect(persistedStats.ipCount).toBe(2)
    } finally {
      rmSync(dir, { recursive: true, force: true })
    }
  })

  test("seeds allTime from opencode.db without attributing historical tokens to current IP and survives DB deletion", async () => {
    const dir = tmpDir()
    try {
      const storeFile = path.join(dir, "infinite-tokens.json")
      const dbFile = path.join(dir, "opencode.db")
      const db = new DatabaseSync(dbFile)
      db.exec(
        "CREATE TABLE session_v2 (id TEXT PRIMARY KEY, tokens_input INTEGER, tokens_output INTEGER, tokens_reasoning INTEGER, tokens_cache_read INTEGER, tokens_cache_write INTEGER)",
      )
      db.prepare("INSERT INTO session_v2 VALUES (?, ?, ?, ?, ?, ?)").run("hist_1", 1000, 200, 50, 5000, 0)
      db.close()

      const tracker = createTokenTracker({
        file: () => storeFile,
        dbFile: () => dbFile,
        getKnownIp: () => "203.0.113.5",
        saveDebounceMs: 0,
      })

      const initial = tracker.getStats()
      expect(initial.allTime.total).toBe(6250)
      expect(initial.ipTokens.total).toBe(0)
      await tracker.flush()

      // Even if opencode.db loses old sessions, persisted allTime remains intact
      rmSync(dbFile)
      const afterDelete = createTokenTracker({
        file: () => storeFile,
        dbFile: () => dbFile,
        getKnownIp: () => "203.0.113.5",
        saveDebounceMs: 0,
      })
      expect(afterDelete.getStats().allTime.total).toBe(6250)
    } finally {
      rmSync(dir, { recursive: true, force: true })
    }
  })
})
