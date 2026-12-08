export * as CliDownload from "./cli-download"

import { createHash } from "node:crypto"
import { chmodSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs"
import nodePath from "node:path"
import { inflateRawSync } from "node:zlib"
import { Effect } from "effect"

// Last resort for the CLI selection in ./cli-source: when no official build is already on the machine, fetch the
// one the official site publishes. The free tier refuses the binary this project compiles, so a shell with no
// official copy to borrow has to get one, and the vendor's own CDN is the only stable place to get it.

const ORIGIN = "https://opencode.ai"
const FEED = `${ORIGIN}/update/api/latest/desktop/opencode`
const DefaultTimeout = 10 * 60 * 1000
// A hard ceiling keeps a compromised feed or a zip bomb from filling memory or disk before the app starts.
const MAX_ARCHIVE_BYTES = 300 * 1024 * 1024
const MAX_BINARY_BYTES = 500 * 1024 * 1024

export interface Target {
  readonly os: "windows" | "linux" | "darwin"
  readonly arch: "x64" | "arm64"
}

export function target(platform: NodeJS.Platform = process.platform, arch: string = process.arch): Target | undefined {
  const os = platform === "win32" ? "windows" : platform === "darwin" ? "darwin" : platform === "linux" ? "linux" : undefined
  const cpu = arch === "x64" || arch === "arm64" ? arch : undefined
  if (!os || !cpu) return undefined
  return { os, arch: cpu }
}

/** electron-builder names the per-platform feed after the target: latest.yml, latest-mac.yml, latest-linux.yml. */
export function feedName(target: Target) {
  return target.os === "darwin" ? "latest-mac.yml" : target.os === "linux" ? "latest-linux.yml" : "latest.yml"
}

/** The feed is a small YAML document; one `version:` line is all that is read, so no parser is pulled in for it. */
export function feedVersion(yaml: string) {
  const found = /^version:[ \t]*'?([0-9][0-9A-Za-z.+-]*)'?[ \t]*$/m.exec(yaml)
  return found?.[1]
}

export function assetUrl(version: string, target: Target) {
  return `${ORIGIN}/files/bin/${version}/opencode-${target.os}-${target.arch}.zip`
}

export function executableName(target: Target) {
  return target.os === "windows" ? "opencode.exe" : "opencode"
}

export class ZipError extends Error {}

/**
 * Minimal ZIP reader for a single stored or deflated entry. Kept here instead of adding a dependency: the shell
 * bundles its main process, and a native or ESM-only unzip module is a build problem for a 40-line job.
 */
export function unzipEntry(archive: Buffer, wanted: string): Buffer {
  const end = findEnd(archive)
  const entries = archive.readUInt16LE(end + 10)
  let cursor = archive.readUInt32LE(end + 16)

  for (let index = 0; index < entries; index++) {
    if (cursor + 46 > archive.length) throw new ZipError("central directory is truncated")
    if (archive.readUInt32LE(cursor) !== 0x02014b50) throw new ZipError("bad central directory signature")

    const method = archive.readUInt16LE(cursor + 10)
    const compressed = archive.readUInt32LE(cursor + 20)
    const uncompressed = archive.readUInt32LE(cursor + 24)
    const nameLength = archive.readUInt16LE(cursor + 28)
    const extraLength = archive.readUInt16LE(cursor + 30)
    const commentLength = archive.readUInt16LE(cursor + 32)
    const localOffset = archive.readUInt32LE(cursor + 42)
    const name = archive.toString("utf8", cursor + 46, cursor + 46 + nameLength)

    if (name === wanted) {
      if (compressed === 0xffffffff || uncompressed === 0xffffffff) throw new ZipError("ZIP64 entries are not handled")
      if (uncompressed > MAX_BINARY_BYTES) throw new ZipError("entry is larger than the download limit")
      if (compressed > MAX_ARCHIVE_BYTES) throw new ZipError("compressed entry is larger than the download limit")
      if (localOffset + 30 > archive.length) throw new ZipError("local header is out of range")
      if (archive.readUInt32LE(localOffset) !== 0x04034b50) throw new ZipError("bad local header signature")

      const localName = archive.readUInt16LE(localOffset + 26)
      const localExtra = archive.readUInt16LE(localOffset + 28)
      const start = localOffset + 30 + localName + localExtra
      if (start + compressed > archive.length) throw new ZipError("entry data is out of range")

      const raw = archive.subarray(start, start + compressed)
      const data = method === 0 ? Buffer.from(raw) : method === 8 ? inflateRawSync(raw) : undefined
      if (!data) throw new ZipError(`unsupported compression method ${method}`)
      if (data.length !== uncompressed) throw new ZipError("decompressed size does not match the directory")

      return data
    }

    cursor += 46 + nameLength + extraLength + commentLength
  }

  throw new ZipError(`${wanted} is not in the archive`)
}

function findEnd(archive: Buffer) {
  const lowest = Math.max(0, archive.length - 65_557)
  for (let cursor = archive.length - 22; cursor >= lowest; cursor--) {
    if (archive.readUInt32LE(cursor) === 0x06054b50) return cursor
  }
  throw new ZipError("end of central directory not found")
}

export interface Downloaded {
  readonly version: string
  readonly binary: string
  readonly downloaded: boolean
}

/**
 * Downloads the official CLI for the version the vendor currently publishes and leaves it under `directory`.
 * Every failure removes what was written and returns undefined, so the caller keeps using the bundled build.
 */
export const ensure = Effect.fn("CliDownload.ensure")(function* (input: {
  readonly directory: string
  readonly platform?: NodeJS.Platform
  readonly arch?: string
  readonly timeout?: number
}) {
  const timeout = input.timeout ?? DefaultTimeout
  const platform = input.platform ?? process.platform
  const wanted = target(platform, input.arch ?? process.arch)

  if (!wanted) {
    yield* Effect.logWarning("official CLI download skipped: unsupported platform", { platform })
    return undefined as Downloaded | undefined
  }

  // The feed is a small YAML file: a dead proxy must not hold the first window for the full download timeout.
  const yaml = yield* Effect.result(fetchText(`${FEED}/${feedName(wanted)}`, Math.min(timeout, 15_000)))
  if (yaml._tag === "Failure") {
    yield* Effect.logWarning("official CLI feed unavailable", { reason: String(yaml.failure) })
    return undefined as Downloaded | undefined
  }

  const version = feedVersion(yaml.success)
  if (!version) {
    yield* Effect.logWarning("official CLI feed has no version")
    return undefined as Downloaded | undefined
  }

  const executable = executableName(wanted)
  const directory = nodePath.join(input.directory, version)
  const destination = nodePath.join(directory, executable)
  const digestFile = `${destination}.sha256`

  if (existsSync(destination)) {
    // The official feed does not publish a hash for this asset, so a cache is trusted only when the hash written
    // after our own download still matches. A file planted at this path is removed and fetched again.
    let cached = false
    try {
      const expected = existsSync(digestFile) ? readFileSync(digestFile, "utf8").trim().toLowerCase() : ""
      const size = statSync(destination).size
      const actual = size <= MAX_BINARY_BYTES ? createHash("sha256").update(readFileSync(destination)).digest("hex") : ""
      cached = /^[0-9a-f]{64}$/.test(expected) && expected === actual
    } catch {
      cached = false
    }
    if (cached) return { version, binary: destination, downloaded: false } satisfies Downloaded
    try {
      rmSync(destination, { force: true })
      rmSync(digestFile, { force: true })
    } catch {
      // The download below writes the destination again; a failed cleanup is not a reason to abort startup.
    }
  }

  const url = assetUrl(version, wanted)
  yield* Effect.logInfo("official CLI download started", { url, version })

  const archive = yield* Effect.result(fetchBytes(url, timeout))
  if (archive._tag === "Failure") {
    yield* Effect.logWarning("official CLI download failed", { url, reason: String(archive.failure) })
    return undefined as Downloaded | undefined
  }
  if (archive.success.length > MAX_ARCHIVE_BYTES) {
    yield* Effect.logWarning("official CLI download is too large", { url, bytes: archive.success.length })
    return undefined as Downloaded | undefined
  }

  const written = yield* Effect.result(Effect.try({
    try: () => {
      const binary = unzipEntry(archive.success, executable)
      if (binary.length > MAX_BINARY_BYTES) throw new Error("unpacked CLI is larger than the limit")
      mkdirSync(directory, { recursive: true })
      const temporary = `${destination}.${process.pid}.tmp`
      writeFileSync(temporary, binary)
      if (platform !== "win32") chmodSync(temporary, 0o755)
      renameSync(temporary, destination)
      // Record our own hash: without it the next start cannot tell this binary from one planted in the cache.
      writeFileSync(digestFile, `${createHash("sha256").update(binary).digest("hex")}\n`)
      return statSync(destination).size
    },
    catch: (error) => new Error(`unpack failed: ${String(error)}`),
  }))
  if (written._tag === "Failure") {
    yield* Effect.logWarning("official CLI unpack failed", { url, reason: String(written.failure) })
    rmSync(directory, { recursive: true, force: true })
    return undefined as Downloaded | undefined
  }

  yield* Effect.logInfo("official CLI download finished", { path: destination, version, bytes: written.success })

  return { version, binary: destination, downloaded: true } satisfies Downloaded
})

// A rejected fetch is a normal, recoverable failure here: the caller keeps the bundled CLI. Effect.promise would turn
// it into a defect, which bypasses the `Effect.result` branches and reaches the startup error page as
// "Desktop IPC handler failed" (seen as ECONNREFUSED 127.0.0.1:40000 when the launcher exported WARP's proxy).
const request = (url: string, timeout: number) =>
  Effect.tryPromise({
    try: () => fetch(url, { signal: AbortSignal.timeout(timeout), redirect: "follow" }),
    catch: (cause) => new Error(`CLI feed unreachable: ${url}`, { cause }),
  })

const body = <A>(url: string, read: () => Promise<A>) =>
  Effect.tryPromise({
    try: read,
    catch: (cause) => new Error(`CLI download interrupted: ${url}`, { cause }),
  })

const fetchText = (url: string, timeout: number) =>
  request(url, timeout).pipe(
    Effect.flatMap((response) =>
      response.ok ? body(url, () => response.text()) : Effect.fail(new Error(`${url} answered HTTP ${response.status}`)),
    ),
  )

const fetchBytes = (url: string, timeout: number) =>
  request(url, timeout).pipe(
    Effect.flatMap((response) =>
      response.ok
        ? body(url, () => response.arrayBuffer()).pipe(Effect.map((bytes) => Buffer.from(bytes)))
        : Effect.fail(new Error(`${url} answered HTTP ${response.status}`)),
    ),
  )
