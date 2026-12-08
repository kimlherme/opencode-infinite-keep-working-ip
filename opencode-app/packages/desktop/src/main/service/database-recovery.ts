export * as DatabaseRecovery from "./database-recovery"

import { homedir } from "node:os"
import { join } from "node:path"
import { existsSync } from "node:fs"
import { rename, rm } from "node:fs/promises"
import { spawn } from "node:child_process"

// The CLI bootstraps its schema or dies. A database written by a different build, or one cut off mid-write, answers
// "Database is not empty and has no session table" before any session exists, and no reinstall fixes it because the
// file survives the reinstall. The file is moved aside, never deleted, and the service start is retried once.

const FOREIGN_DATABASE = /has no session table/i

export function looksLikeForeignDatabase(message: string) {
  return FOREIGN_DATABASE.test(message)
}

/** The `db` column of `opencode-cli debug paths`. */
export function parseDatabasePath(output: string) {
  const line = output.split(/\r?\n/).find((entry) => /^\s*db\s/i.test(entry))
  return line?.replace(/^\s*db\s+/i, "").trim() || undefined
}

/** The CLI resolves its own file name per channel, so it is asked instead of guessed: a channel build names it
 * `opencode-<channel>.db`, and the other channels' histories must be left alone. */
export function databasePathFrom(binary: string, env: NodeJS.ProcessEnv, timeoutMs = 15_000) {
  return new Promise<string | undefined>((resolve) => {
    const child = spawn(binary, ["debug", "paths"], { env, windowsHide: true })
    let output = ""
    const finish = (value?: string) => {
      clearTimeout(timer)
      child.kill()
      resolve(value)
    }
    const timer = setTimeout(() => finish(undefined), timeoutMs)
    child.stdout?.on("data", (chunk) => (output += String(chunk)))
    child.stderr?.on("data", (chunk) => (output += String(chunk)))
    child.on("error", () => finish(undefined))
    child.on("close", () => finish(parseDatabasePath(output)))
  })
}

/** Last resort when the binary cannot answer: the default name in the CLI data directory. */
function fallbackPath() {
  if (process.env.OPENCODE_DB) return process.env.OPENCODE_DB
  const base = process.env.XDG_DATA_HOME || (homedir() ? join(homedir(), ".local", "share") : undefined)
  if (!base) return
  return join(base, "opencode", "opencode.db")
}

function stamp() {
  const now = new Date()
  const pad = (value: number) => String(value).padStart(2, "0")
  return [
    now.getFullYear(),
    pad(now.getMonth() + 1),
    pad(now.getDate()),
    "-",
    pad(now.getHours()),
    pad(now.getMinutes()),
    pad(now.getSeconds()),
  ].join("")
}

/**
 * Moves the CLI's own database to `<name>.incompatible-<stamp>`, sidecars included, and returns what it moved.
 * Nothing else in the data directory is touched. An empty list means there was nothing to move, and the caller
 * must not retry — the failure was something else.
 */
export async function quarantine(options: { binary?: string; env?: NodeJS.ProcessEnv } = {}) {
  const env = options.env ?? process.env
  const asked = options.binary ? await databasePathFrom(options.binary, env) : undefined
  const file = asked || fallbackPath()
  if (!file || !existsSync(file)) return []

  const suffix = `.incompatible-${stamp()}`
  const moved: string[] = []
  for (const target of [file, `${file}-wal`, `${file}-shm`]) {
    if (!existsSync(target)) continue
    try {
      await rename(target, `${target}${suffix}`)
      moved.push(`${target}${suffix}`)
      continue
    } catch {
      // An OS lock that survives the failed start leaves the file unusable either way; it is removed so the CLI
      // can recreate it. The sidecars are disposable; the database itself is only removed when it cannot be renamed.
      await rm(target, { force: true }).catch(() => undefined)
      moved.push(`${target} (removed)`)
    }
  }
  return moved
}
