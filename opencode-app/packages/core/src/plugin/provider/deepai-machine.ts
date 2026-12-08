export * as DeepAIMachine from "./deepai-machine.js"

import { existsSync } from "node:fs"
import { createRequire } from "node:module"
import path from "node:path"

const require = createRequire(import.meta.url)

function loadAddon() {
  const execDir = path.dirname(process.execPath)
  const nativeDir = process.env.OPENCODE_NATIVE_DIR
  const resDir = process.env.OPENCODE_RESOURCES_PATH
  const localApp = process.env.LOCALAPPDATA
  const candidates = [
    nativeDir ? path.join(nativeDir, "deepai-machine-rs", "index.cjs") : "",
    resDir ? path.join(resDir, "native", "deepai-machine-rs", "index.cjs") : "",
    path.join(execDir, "native", "deepai-machine-rs", "index.cjs"),
    path.join(execDir, "..", "native", "deepai-machine-rs", "index.cjs"),
    path.join(import.meta.dirname, "rust", "deepai-machine-rs", "index.cjs"),
    localApp
      ? path.join(localApp, "Programs", "ai.opencode.desktop", "resources", "native", "deepai-machine-rs", "index.cjs")
      : "",
  ].filter(Boolean)
  for (const c of candidates) {
    if (existsSync(c)) {
      return require(c) as { headers(): Record<string, string>; rotate(): string }
    }
  }
  return undefined
}

const native = loadAddon()

export function headers(): Promise<Record<string, string>> {
  return Promise.resolve(native ? native.headers() : {})
}

export function rotate(): string {
  const id = native ? native.rotate() : crypto.randomUUID()
  process.env.OPENCODE_DEEPAI_MACHINE = id
  return id
}
