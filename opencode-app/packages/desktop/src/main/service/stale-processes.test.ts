import { describe, expect, test } from "bun:test"
import { Effect } from "effect"
import { StaleProcesses } from "./stale-processes"

const own = "C:\\Users\\x\\AppData\\Local\\Programs\\ai.opencode.desktop\\OpenCode.exe"
const staged = "C:\\Users\\x\\AppData\\Roaming\\ai.opencode.desktop\\cli\\2.3.2-x64\\opencode-cli.exe"
const downloaded = "C:\\Users\\x\\AppData\\Roaming\\ai.opencode.desktop\\cli-download\\2.3.2\\opencode.exe"
const bundled = "C:\\Users\\x\\AppData\\Local\\Programs\\ai.opencode.desktop\\resources\\opencode-cli.exe"
const roots = [
  "C:\\Users\\x\\AppData\\Roaming\\ai.opencode.desktop",
  "C:\\Users\\x\\AppData\\Local\\Programs\\ai.opencode.desktop\\resources",
]
// Another build of the same product keeps its own data directory and the same CLI file name.
const rune = "C:\\Users\\x\\AppData\\Roaming\\rune-opencode\\cli\\2.61.0-x64\\opencode-cli.exe"
const globalCli = "C:\\Users\\x\\.opencode\\bin\\opencode.exe"

describe("isStaleCliPath", () => {
  test("matches a staged CLI, a downloaded one and the bundled copy", () => {
    expect(StaleProcesses.isStaleCliPath(staged, own, roots)).toBe(true)
    expect(StaleProcesses.isStaleCliPath(downloaded, own, roots)).toBe(true)
    expect(StaleProcesses.isStaleCliPath(bundled, own, roots)).toBe(true)
  })

  test("never matches the desktop app, even though Windows treats the names as the same", () => {
    expect(StaleProcesses.isStaleCliPath(own, own, roots)).toBe(false)
    expect(StaleProcesses.isStaleCliPath("C:\\Users\\x\\AppData\\Local\\Programs\\ai.opencode.desktop\\OpenCode.exe", own, roots)).toBe(false)
    expect(StaleProcesses.isStaleCliPath("C:\\Windows\\System32\\notepad.exe", own, roots)).toBe(false)
    expect(StaleProcesses.isStaleCliPath(undefined, own, roots)).toBe(false)
  })

  test("leaves a sibling build's service alone", () => {
    expect(StaleProcesses.isStaleCliPath(rune, own, roots)).toBe(false)
    expect(StaleProcesses.isStaleCliPath(globalCli, own, roots)).toBe(false)
  })

  test("matches nothing when no root is known", () => {
    expect(StaleProcesses.isStaleCliPath(staged, own, [])).toBe(false)
  })
})

describe("looksLikeStaleProcess", () => {
  test("recognises the failures a leftover CLI produces", () => {
    expect(StaleProcesses.looksLikeStaleProcess("listen EADDRINUSE: address already in use 127.0.0.1:2323")).toBe(true)
    expect(StaleProcesses.looksLikeStaleProcess("SqliteError: database is locked")).toBe(true)
    expect(StaleProcesses.looksLikeStaleProcess("EPERM: operation not permitted, unlink")).toBe(true)
  })

  test("ignores an unrelated failure", () => {
    expect(StaleProcesses.looksLikeStaleProcess("Timed out waiting for the background service to start")).toBe(false)
    expect(StaleProcesses.looksLikeStaleProcess("ENOENT: no such file or directory")).toBe(false)
  })
})

describe("stale", () => {
  test("keeps the CLI processes and drops the rest, including this one and a sibling build", () => {
    const found = StaleProcesses.stale(
      [
        { pid: process.pid, path: staged },
        { pid: 4242, path: staged },
        { pid: 4243, path: "C:\\Program Files\\Other\\thing.exe" },
        { pid: 4244, path: rune },
      ],
      own,
      roots,
    )

    expect(found).toEqual([{ pid: 4242, path: staged }])
  })
})

describe("list", () => {
  test("reads this machine's processes and finds itself among them", async () => {
    const processes = await Effect.runPromise(StaleProcesses.list())
    expect(processes.some((entry) => entry.pid === process.pid)).toBe(true)
  })
})
