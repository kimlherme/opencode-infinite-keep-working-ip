export * as CliSource from "./cli-source"

import { existsSync, readdirSync } from "node:fs"
import nodePath from "node:path"
import { spawn } from "node:child_process"
import { Effect } from "effect"
import { parseCliVersion } from "./cli-version"

// Where the shell looks for an OpenCode CLI it did not build. The free tier refuses some self-built binaries
// at the edge while the official one answers, so running an official build is the supported way out; see the
// 2.60.20 notes in the repository README.
export interface Candidate {
  /** `override` came from the environment and must not be silently replaced. */
  readonly origin: "override" | "installed" | "staged"
  readonly binary: string
}

const executable = "opencode-cli.exe"

/** The official desktop app keeps its CLI in resources/ next to its own executable. */
export function installedPaths(input: {
  readonly platform: NodeJS.Platform
  readonly env: NodeJS.ProcessEnv
  readonly home: string
}): string[] {
  if (input.platform === "win32") {
    const local = input.env.LOCALAPPDATA
    if (!local) return []
    return [
      nodePath.join(local, "Programs", "ai.opencode.desktop", "resources", executable),
      nodePath.join(local, "Programs", "ai.opencode.desktop.dev", "resources", executable),
    ]
  }

  if (input.platform === "darwin") {
    return [
      "/Applications/OpenCode.app/Contents/Resources/opencode-cli",
      nodePath.join(input.home, "Applications", "OpenCode.app", "Contents", "Resources", "opencode-cli"),
    ]
  }

  return ["/opt/OpenCode/resources/opencode-cli", "/usr/lib/opencode/resources/opencode-cli"]
}

/**
 * The official app's own updater downloads a CLI per version into `<appData>/ai.opencode.desktop/cli/<version>-<arch>/`.
 * Picking the highest version there is what makes the shell follow the official releases without downloading anything itself.
 */
export function newestStage(directories: readonly string[], arch: string = process.arch): string | undefined {
  const suffix = `-${arch}`
  const versions = directories
    .filter((name) => name.endsWith(suffix))
    .map((name) => ({ name, version: name.slice(0, -suffix.length) }))
    .filter((entry) => entry.version.length > 0)

  if (versions.length === 0) return undefined

  // Plain semver ordering on dotted numbers; the official channel only ever ships x.y.z here.
  const weight = (version: string) => version.split(".").map((part) => Number.parseInt(part, 10) || 0)

  return versions
    .sort((left, right) => {
      const a = weight(left.version)
      const b = weight(right.version)
      for (let index = 0; index < Math.max(a.length, b.length); index++) {
        const difference = (b[index] ?? 0) - (a[index] ?? 0)
        if (difference !== 0) return difference
      }
      return 0
    })
    .at(0)?.name
}

/** Ordered candidates, cheapest and most trusted first. Missing paths are dropped, never guessed. */
export function candidates(input: {
  readonly platform: NodeJS.Platform
  readonly env: NodeJS.ProcessEnv
  readonly home: string
  readonly appData: string
  readonly arch?: string
}): Candidate[] {
  const found: Candidate[] = []

  const override = input.env.OPENCODE_DESKTOP_CLI_BINARY?.trim()
  if (override) found.push({ origin: "override", binary: override })

  for (const binary of installedPaths(input)) found.push({ origin: "installed", binary })

  const stageRoot = nodePath.join(input.appData, "ai.opencode.desktop", "cli")
  if (existsSync(stageRoot)) {
    let entries: string[] = []
    try {
      entries = readdirSync(stageRoot)
    } catch {
      entries = []
    }
    const newest = newestStage(entries, input.arch)
    if (newest) found.push({ origin: "staged", binary: nodePath.join(stageRoot, newest, executableName(input.platform)) })
  }

  return found.filter((candidate) => candidate.origin === "override" || existsSync(candidate.binary))
}

export function executableName(platform: NodeJS.Platform) {
  return platform === "win32" ? executable : "opencode-cli"
}

export class VersionUnreadable extends Error {}

/**
 * This project builds its CLI with a `0.0.0-<channel>-<timestamp>` version so it never collides with an official
 * release. That prefix is also the mark of a binary the free tier may refuse, so the automatic search skips it:
 * an official build is the only thing worth following.
 */
export function isOfficial(version: string) {
  return !version.startsWith("0.0.0-")
}

/** The version comes from the binary itself: a version file next to it can belong to a build that was replaced. */
export const versionOf = (binary: string) =>
  Effect.callback<string, VersionUnreadable>((resume) => {
    const child = spawn(binary, ["--version"], { windowsHide: true, stdio: ["ignore", "pipe", "pipe"] })
    let output = ""
    const settle = (error?: VersionUnreadable) => {
      clearTimeout(timer)
      if (error) resume(Effect.fail(error))
      else
        try {
          resume(Effect.succeed(parseCliVersion(output).trim()))
        } catch (parseError) {
          resume(Effect.fail(new VersionUnreadable(String(parseError))))
        }
    }
    // A first run can sit behind an antivirus scan of a 260 MB executable.
    const timer = setTimeout(() => {
      child.kill()
      settle(new VersionUnreadable(`timed out reading the version of ${binary}`))
    }, 30_000)
    child.stdout?.on("data", (chunk) => (output += String(chunk)))
    child.stderr?.on("data", (chunk) => (output += String(chunk)))
    child.on("error", (error) => settle(new VersionUnreadable(error.message)))
    child.on("close", () => settle())
    return Effect.sync(() => clearTimeout(timer))
  })
