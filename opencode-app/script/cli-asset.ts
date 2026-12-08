#!/usr/bin/env bun
// The CLI the Rune app ships beside itself: `opencode-cli[.exe]` plus `opencode-cli.version`.
// One source of truth for both scripts that stage it (build-rune.ts, sync-shared-assets.ts), so a
// build either finds the CLI it just compiled or fails, instead of shipping without one.
import { chmod, copyFile, writeFile } from "node:fs/promises"
import { existsSync, statSync } from "node:fs"
import { execFileSync } from "node:child_process"
import path from "node:path"

const root = path.resolve(import.meta.dir, "..")
const cliDist = path.join(root, "packages", "cli", "dist")
const resources = path.join(root, "packages", "desktop", "resources")

export function cliAssetName(platform: string = process.platform) {
  return platform === "win32" ? "opencode-cli.exe" : "opencode-cli"
}

function osTag(platform: string) {
  if (platform === "win32") return "windows"
  if (platform === "darwin") return "macos"
  return "linux"
}

function archTag(arch: string) {
  if (arch === "x64") return "x64"
  if (arch === "arm64") return "arm64"
  return arch
}

// `packages/cli` writes `dist/cli-<os>-<arch>[-baseline]/opencode[.exe]` (BUILD.md step 2); the
// older `opencode-<platform>-<arch>/bin/` layout and the desktop resources copy stay as fallbacks.
export function cliCandidates(platform: string = process.platform, arch: string = process.arch) {
  const tag = `${osTag(platform)}-${archTag(arch)}`
  const exe = platform === "win32" ? "opencode.exe" : "opencode"
  return [
    path.join(cliDist, `cli-${tag}-baseline`, "bin", exe),
    path.join(cliDist, `cli-${tag}`, "bin", exe),
    path.join(cliDist, `cli-${tag}-baseline`, exe),
    path.join(cliDist, `cli-${tag}`, exe),
    path.join(cliDist, `opencode-${platform}-${arch}`, "bin", exe),
    path.join(resources, cliAssetName(platform)),
  ]
}

export function findCli(platform: string = process.platform, arch: string = process.arch) {
  return cliCandidates(platform, arch).find((p) => existsSync(p) && statSync(p).isFile())
}

// The version the app stages the sidecar under (`cli/<version>-<arch>`): the binary is the only
// truth here, because `packages/cli/package.json` carries the upstream version, not the build's.
export function readCliVersion(binary: string) {
  const output = execFileSync(binary, ["--version"], {
    encoding: "utf8",
    timeout: 120_000,
    windowsHide: true,
    stdio: ["ignore", "pipe", "ignore"],
  })
  const match = output.match(/(\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?)\s*$/)
  if (!match) throw new Error(`Could not read a version from ${binary} --version: ${output.trim()}`)
  return match[1]
}

export interface StagedCli {
  source: string
  version: string
}

/// Copies the built CLI into `targetDir` as `opencode-cli[.exe]` with its `opencode-cli.version`.
/// Skips a target that already holds the same binary (same size, not older than the source).
/// Throws when no CLI was built: a package without one runs on the system CLI, which is not
/// this source tree's.
export async function stageCli(targetDir: string, options: { force?: boolean } = {}): Promise<StagedCli> {
  const name = cliAssetName()
  const dest = path.join(targetDir, name)
  const source = findCli()
  if (!source) {
    throw new Error(
      `No CLI binary found. Tried:\n  ${cliCandidates().join("\n  ")}\n` +
        "Build it first: cd packages/cli && bun run build --single --baseline",
    )
  }
  if (options.force || isStale(source, dest)) {
    await copyFile(source, dest)
    if (process.platform !== "win32") await chmod(dest, 0o755)
  }
  const version = readCliVersion(dest)
  await writeFile(path.join(targetDir, "opencode-cli.version"), `${version}\n`)
  return { source, version }
}

// A rebuilt CLI differs in size or is newer than the staged copy; the same file never is.
function isStale(source: string, dest: string) {
  if (path.resolve(source) === path.resolve(dest)) return false
  if (!existsSync(dest)) return true
  const s = statSync(source)
  const d = statSync(dest)
  return s.size !== d.size || s.mtimeMs > d.mtimeMs
}
