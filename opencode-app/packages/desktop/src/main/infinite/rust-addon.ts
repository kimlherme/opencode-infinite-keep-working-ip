import { existsSync } from "node:fs"
import { createRequire } from "node:module"
import path from "node:path"

const require = createRequire(import.meta.url)

export function resolveNativeDir(): string | undefined {
  const dirs = [
    process.env.OPENCODE_NATIVE_DIR,
    process.resourcesPath ? path.join(process.resourcesPath, "native") : "",
    process.env.OPENCODE_RESOURCES_PATH ? path.join(process.env.OPENCODE_RESOURCES_PATH, "native") : "",
    path.resolve(import.meta.dirname, "../../resources/native"),
    path.resolve(import.meta.dirname, "../../../resources/native"),
    path.join(import.meta.dirname, "rust"),
  ].filter((d): d is string => Boolean(d))
  return dirs.find((d) => existsSync(path.join(d, "deepai-machine-rs", "index.cjs"))) ?? dirs.find((d) => existsSync(d))
}

export function loadRustAddon<T>(crate: string): T {
  const candidates = [
    process.resourcesPath ? path.join(process.resourcesPath, "native", crate, "index.cjs") : "",
    path.join(import.meta.dirname, "rust", crate, "index.cjs"),
    path.resolve(import.meta.dirname, "../../resources/native", crate, "index.cjs"),
    path.resolve(import.meta.dirname, "../../../resources/native", crate, "index.cjs"),
  ].filter(Boolean)

  for (const candidate of candidates) {
    if (existsSync(candidate)) return require(candidate) as T
  }
  throw new Error(`Missing native Rust addon for ${crate}. Looked in: ${candidates.join(", ")}`)
}
