#!/usr/bin/env bun
/**
 * `bun script/build-rune-portable.ts --version 2.61.1 --payload <bundle.zip|.tar.gz> --out <file>`
 *
 * Wraps a packed Rune bundle (the zip on Windows, the tar.gz on Linux) into one portable
 * executable (crates/rune-portable): the person downloads one file and runs it.
 */
import path from "node:path"
import { $ } from "bun"

function arg(name: string) {
  const i = process.argv.indexOf(`--${name}`)
  const value = i === -1 ? undefined : process.argv[i + 1]
  if (!value || value.startsWith("--")) throw new Error(`--${name} is required`)
  return value
}

const version = arg("version")
const payload = path.resolve(arg("payload"))
const out = path.resolve(arg("out"))
if (!(await Bun.file(payload).exists())) throw new Error(`missing payload: ${payload}`)

const root = path.join(import.meta.dir, "..")
const crate = path.join(root, "crates", "rune-portable")
const target = path.join(crate, "target")
await $`cargo build --release --manifest-path ${path.join(crate, "Cargo.toml")} --target-dir ${target}`.env({
  ...process.env,
  RUNE_PORTABLE_PAYLOAD: payload,
  RUNE_PORTABLE_VERSION: version,
})
const exe = process.platform === "win32" ? "rune-portable.exe" : "rune-portable"
await $`cp ${path.join(target, "release", exe)} ${out}`
console.log(`[build-rune-portable] ${path.relative(process.cwd(), out)} (${version}, ${(Bun.file(out).size / 1048576).toFixed(0)} MB)`)
