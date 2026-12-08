#!/usr/bin/env bun
import { cp, mkdir, rm } from "node:fs/promises"
import { existsSync } from "node:fs"
import path from "node:path"
import { stageCli } from "./cli-asset"

const root = path.resolve(import.meta.dir, "..")
const desktopResources = path.join(root, "packages", "desktop", "resources")

const args = process.argv.slice(2)
const targetFlagIdx = args.indexOf("--target")
const targetDir =
  targetFlagIdx !== -1 && args[targetFlagIdx + 1]
    ? path.resolve(root, args[targetFlagIdx + 1])
    : path.join(root, "dist", "rune")

await mkdir(targetDir, { recursive: true })

async function copyIfExists(src: string, dest: string) {
  if (!existsSync(src)) return false
  await rm(dest, { recursive: true, force: true })
  await cp(src, dest, { recursive: true })
  return true
}

// The CLI plus its `opencode-cli.version`: the app stages its background service under that
// version, and the file is what it reads instead of spawning the 250 MB binary at startup.
const staged = await stageCli(targetDir)
console.log(`[sync-shared-assets] staged ${path.basename(path.join(targetDir, process.platform === "win32" ? "opencode-cli.exe" : "opencode-cli"))} ${staged.version} from ${path.relative(root, staged.source)}`)

// Tor and the tunnel helpers go to resources/ through stageRuneTools (build-rune.ts), which also
// refuses a package without them; a second copy beside the exe only doubled the download.
for (const item of ["provider-profile.json"]) {
  const src = path.join(desktopResources, item)
  if (await copyIfExists(src, path.join(targetDir, item))) {
    console.log(`[sync-shared-assets] staged ${item}`)
  }
}
