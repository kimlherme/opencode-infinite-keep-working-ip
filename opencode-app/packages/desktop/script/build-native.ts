#!/usr/bin/env bun
import { $ } from "bun"
import { cp, mkdir, readdir, rm } from "node:fs/promises"
import { existsSync } from "node:fs"
import path from "node:path"

// The main process loads the Infinite engine as napi-rs addons from resources/native/<crate>/
// (src/main/infinite/rust-addon.ts), and electron-builder ships that folder as extraResources.
// Builds every addon crate for this machine and stages <crate>/index.cjs beside its <lib>.node.
// An addon is native code: it can only be built for the OS and CPU that runs this script.
const dir = path.resolve(import.meta.dir, "..")
const root = path.resolve(dir, "../..")
const out = path.join(dir, "resources", "native")
const crates = [
  ...(await readdir(path.join(dir, "src/main/infinite/rust"), { withFileTypes: true }))
    .filter((e) => e.isDirectory() && existsSync(path.join(e.parentPath, e.name, "index.cjs")))
    .map((e) => path.join(e.parentPath, e.name)),
  // Optional for the app (the provider falls back without it), but the CLI looks for it in the same folder.
  path.join(root, "packages/core/src/plugin/provider/rust/deepai-machine-rs"),
]

const target = (JSON.parse(await $`cargo metadata --format-version 1 --no-deps`.cwd(root).text()) as {
  target_directory: string
}).target_directory
await $`cargo build --release ${crates.flatMap((c) => ["-p", path.basename(c)])}`.cwd(root)

await rm(out, { recursive: true, force: true })
for (const crate of crates) {
  const name = path.basename(crate)
  const lib = name.replaceAll("-", "_")
  const built =
    process.platform === "win32" ? `${lib}.dll` : process.platform === "darwin" ? `lib${lib}.dylib` : `lib${lib}.so`
  const dest = path.join(out, name)
  await mkdir(dest, { recursive: true })
  await cp(path.join(crate, "index.cjs"), path.join(dest, "index.cjs"))
  await cp(path.join(target, "release", built), path.join(dest, `${lib}.node`))
}
console.log(`[build-native] staged ${crates.length} addons in ${path.relative(dir, out)}`)
