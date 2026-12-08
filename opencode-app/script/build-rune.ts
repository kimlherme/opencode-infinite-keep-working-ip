#!/usr/bin/env bun
import { $ } from "bun"
import { cp, mkdir } from "node:fs/promises"
import { existsSync } from "node:fs"
import path from "node:path"
import { Script } from "../packages/script/src"
import { stageRuneTools } from "./rune-tools"

const root = path.resolve(import.meta.dir, "..")
const argv = process.argv.slice(2)
const args = new Set(argv)

const fast = args.has("--fast")
const fullRelease = args.has("--release")
const profileFlagIdx = argv.indexOf("--profile")
const profileFlag = profileFlagIdx !== -1 ? argv[profileFlagIdx + 1] : undefined
// `--profile release-thin`: thin LTO, near-`release` runtime at a fraction of its memory, for
// machines that cannot give fat LTO the ~10 GB it takes.
const profile = profileFlag || (fast ? "dev-fast" : fullRelease ? "release" : "release-quick")
const outFlagIdx = argv.indexOf("--out")
const outDir =
  outFlagIdx !== -1 && argv[outFlagIdx + 1] ? path.resolve(root, argv[outFlagIdx + 1]) : path.join(root, "dist", "rune")
const cargoArgs = ["build", "--profile", profile, "-p", "opencode-desktop"]
if (fast) {
  cargoArgs.push("--no-default-features", "--features", "knobs")
}

// A build without a channel compiles as `local`: no window title, no updater, and the sidecar
// stages under `cli/0.0.0-...`. Name the build (channel and version) the way the rest of the
// repository does, from OPENCODE_CHANNEL / OPENCODE_VERSION, so `build.rs` bakes both in.
// `--fast` is the edit-run loop: it stays a `local` build (plugins off disk, its own id) even
// when the shell exports a channel, and it takes the version from the crate instead.
const channel = fast ? "local" : process.env["OPENCODE_RUNE_BUILD_CHANNEL"] || Script.channel
const version = fast ? undefined : process.env["OPENCODE_RUNE_VERSION"] || Script.version
const title = process.env["OPENCODE_RUNE_WINDOW_TITLE"]
const buildEnv: Record<string, string> = {
  ...(process.env as Record<string, string>),
  OPENCODE_RUNE_BUILD_CHANNEL: channel,
}
if (version) buildEnv["OPENCODE_RUNE_VERSION"] = version
if (title) buildEnv["OPENCODE_RUNE_WINDOW_TITLE"] = title
console.log(`[build-rune] profile=${profile} channel=${channel} version=${version ?? "(crate)"}`)

await $`bun run ${path.join(root, "script", "cargo.ts")} ${cargoArgs}`.cwd(root).env(buildEnv)

const metadataRaw = await $`cargo metadata --quiet --no-deps --format-version 1`.cwd(root).text()
const metadata = JSON.parse(metadataRaw) as { target_directory: string }
const binName = process.platform === "win32" ? "opencode-desktop.exe" : "opencode-desktop"
const exeSrc = path.join(metadata.target_directory, profile, binName)
if (!existsSync(exeSrc)) {
  throw new Error(`Expected built Rune binary at ${exeSrc}`)
}

await mkdir(outDir, { recursive: true })
await cp(exeSrc, path.join(outDir, binName))
console.log(`[build-rune] staged ${path.relative(root, path.join(outDir, binName))}`)

await $`bun run ${path.join(root, "script", "sync-shared-assets.ts")} --target ${path.relative(root, outDir)}`.cwd(root)

// Tor and built-in WARP run from binaries beside the app. Without them the buttons still render and
// every connect fails with "missing from this build", so the package must not ship without them.
await stageRuneTools({
  outDir,
  resources: path.join(root, "packages", "desktop", "resources"),
  requireTools: !fast,
})

// AGENTS.md presets (`agents/*.md` at the repository root) are read from beside the executable.
await cp(path.join(root, "..", "agents"), path.join(outDir, "agents"), { recursive: true })

// The app runs the bundled CLI as its background service; a package without one silently falls
// back to whatever CLI is on PATH, which is a different program's.
const cliName = process.platform === "win32" ? "opencode-cli.exe" : "opencode-cli"
for (const required of [cliName, "opencode-cli.version"]) {
  if (!existsSync(path.join(outDir, required))) {
    throw new Error(`Build is missing ${required} in ${outDir}`)
  }
}
