import { describe, expect, test } from "bun:test"
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises"
import { existsSync } from "node:fs"
import { tmpdir } from "node:os"
import path from "node:path"
import { runeToolPlan, stageRuneTools } from "./rune-tools"

async function scratch() {
  const dir = await mkdtemp(path.join(tmpdir(), "rune-tools-"))
  return dir
}

async function touch(file: string) {
  await mkdir(path.dirname(file), { recursive: true })
  await writeFile(file, "x")
}

describe("runeToolPlan", () => {
  test("windows needs portable Tor, and the tunnel", async () => {
    const resources = await scratch()
    await touch(path.join(resources, "tor", "Tor", "tor.exe"))
    await touch(path.join(resources, "bin", "wireproxy.exe"))

    const plan = runeToolPlan("win32", resources, "x64")

    expect(plan.missing).toEqual([])
    expect(plan.copies).toEqual([
      { from: path.join(resources, "tor"), to: "tor" },
      ...["wireproxy.exe"].map((tool) => ({
        from: path.join(resources, "bin", tool),
        to: path.join("bin", tool),
      })),
    ])
    await rm(resources, { recursive: true, force: true })
  })

  test("names the files that are missing instead of shipping a silent gap", async () => {
    const resources = await scratch()

    const plan = runeToolPlan("win32", resources, "x64")

    expect(plan.copies).toEqual([])
    expect(plan.missing).toEqual([
      path.join(resources, "tor", "Tor", "tor.exe"),
      path.join(resources, "bin", "wireproxy.exe"),
    ])
    await rm(resources, { recursive: true, force: true })
  })

  test("linux borrows the system Tor and only needs its own tunnel", async () => {
    const resources = await scratch()
    await touch(path.join(resources, "bin", "wireproxy-linux-arm64"))
    await touch(path.join(resources, "bin", "wireproxy.exe"))

    const plan = runeToolPlan("linux", resources, "arm64")

    expect(plan.missing).toEqual([])
    // Other platforms' helpers in the same folder stay out of the package.
    expect(plan.copies).toEqual([
      { from: path.join(resources, "bin", "wireproxy-linux-arm64"), to: path.join("bin", "wireproxy-linux-arm64") },
    ])
    await rm(resources, { recursive: true, force: true })
  })
})

describe("stageRuneTools", () => {
  test("copies the tools into resources/", async () => {
    const resources = await scratch()
    const outDir = await scratch()
    await touch(path.join(resources, "tor", "Tor", "tor.exe"))
    await touch(path.join(resources, "bin", "wireproxy.exe"))

    await stageRuneTools({ outDir, resources, platform: "win32", arch: "x64", requireTools: true })

    expect(existsSync(path.join(outDir, "resources", "tor", "Tor", "tor.exe"))).toBe(true)
    expect(existsSync(path.join(outDir, "resources", "bin", "wireproxy.exe"))).toBe(true)
    await rm(resources, { recursive: true, force: true })
    await rm(outDir, { recursive: true, force: true })
  })

  test("refuses a package built without them, and lets the edit loop run", async () => {
    const resources = await scratch()
    const outDir = await scratch()

    await expect(
      stageRuneTools({ outDir, resources, platform: "win32", arch: "x64", requireTools: true }),
    ).rejects.toThrow("Tor/WARP tooling is missing")
    await stageRuneTools({ outDir, resources, platform: "win32", arch: "x64", requireTools: false })

    await rm(resources, { recursive: true, force: true })
    await rm(outDir, { recursive: true, force: true })
  })
})