import { describe, expect, test } from "bun:test"
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { CliSource } from "./cli-source"

describe("newestStage", () => {
  test("picks the highest dotted version, not the newest directory entry", () => {
    expect(CliSource.newestStage(["2.2.9-x64", "2.3.10-x64", "2.3.2-x64"])).toBe("2.3.10-x64")
  })

  test("ignores other architectures and empty names", () => {
    expect(CliSource.newestStage(["2.3.2-arm64", "-x64", "2.2.20-x64"], "x64")).toBe("2.2.20-x64")
  })

  test("returns undefined when nothing matches the architecture", () => {
    expect(CliSource.newestStage(["2.3.2-arm64"], "x64")).toBeUndefined()
    expect(CliSource.newestStage([], "x64")).toBeUndefined()
  })
})

describe("installedPaths", () => {
  test("uses LOCALAPPDATA on Windows and the app bundles on macOS", () => {
    expect(CliSource.installedPaths({ platform: "win32", env: { LOCALAPPDATA: "C:\\Users\\x\\AppData\\Local" }, home: "C:\\Users\\x" })[0]).toBe(
      join("C:\\Users\\x\\AppData\\Local", "Programs", "ai.opencode.desktop", "resources", "opencode-cli.exe"),
    )
    expect(CliSource.installedPaths({ platform: "win32", env: {}, home: "C:\\Users\\x" })).toEqual([])
    expect(CliSource.installedPaths({ platform: "darwin", env: {}, home: "/Users/x" })[0]).toBe(
      "/Applications/OpenCode.app/Contents/Resources/opencode-cli",
    )
  })
})

describe("candidates", () => {
  const root = mkdtempSync(join(tmpdir(), "cli-source-"))

  test("keeps the override first even when it does not exist, so the caller can fail loudly", () => {
    const found = CliSource.candidates({
      platform: "win32",
      env: { LOCALAPPDATA: root, OPENCODE_DESKTOP_CLI_BINARY: join(root, "missing.exe") },
      home: root,
      appData: root,
    })

    expect(found[0]).toEqual({ origin: "override", binary: join(root, "missing.exe") })
  })

  test("drops installed paths that are not on disk and adds the newest staged copy", () => {
    const local = join(root, "Local")
    const installed = join(local, "Programs", "ai.opencode.desktop", "resources", "opencode-cli.exe")
    mkdirSync(join(installed, ".."), { recursive: true })
    writeFileSync(installed, "")

    const stage = join(root, "ai.opencode.desktop", "cli", "2.3.2-x64")
    mkdirSync(stage, { recursive: true })
    writeFileSync(join(stage, "opencode-cli.exe"), "")

    const found = CliSource.candidates({ platform: "win32", env: { LOCALAPPDATA: local }, home: root, appData: root })

    expect(found.map((candidate) => candidate.origin)).toEqual(["installed", "staged"])
    expect(found[1]?.binary).toBe(join(stage, "opencode-cli.exe"))
  })
})

describe("isOfficial", () => {
  test("an official release version is plain semver, a self-built one is not", () => {
    expect(CliSource.isOfficial("2.3.2")).toBe(true)
    expect(CliSource.isOfficial("0.0.0-prod-202611221158")).toBe(false)
    expect(CliSource.isOfficial("0.0.0-infinite-desktop-2.2.20-202611191310")).toBe(false)
  })
})
