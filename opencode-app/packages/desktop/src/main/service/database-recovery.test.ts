import { afterEach, describe, expect, test } from "bun:test"
import { mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { DatabaseRecovery } from "./database-recovery"

const dirs: string[] = []
const keep = () => {
  const dir = mkdtempSync(join(tmpdir(), "oc-db-"))
  dirs.push(dir)
  return dir
}

afterEach(() => {
  for (const dir of dirs.splice(0)) rmSync(dir, { recursive: true, force: true })
  delete process.env.XDG_DATA_HOME
  delete process.env.OPENCODE_DB
})

describe("DatabaseRecovery", () => {
  test("only the bootstrap message counts", () => {
    expect(DatabaseRecovery.looksLikeForeignDatabase("Error: Database is not empty and has no session table")).toBe(true)
    expect(DatabaseRecovery.looksLikeForeignDatabase("EADDRINUSE: port 13420")).toBe(false)
  })

  test("renames the database it is pointed at, sidecars included, and leaves other channels alone", async () => {
    const home = keep()
    const data = join(home, "opencode")
    rmSync(data, { recursive: true, force: true })
    mkdirSync(data, { recursive: true })
    writeFileSync(join(data, "opencode.db"), "garbage")
    writeFileSync(join(data, "opencode.db-wal"), "wal")
    writeFileSync(join(data, "opencode-demo.db"), "another channel")

    process.env.XDG_DATA_HOME = home
    const moved = await DatabaseRecovery.quarantine()

    expect(moved.length).toBe(2)
    const names = readdirSync(data)
    expect(names.some((name) => name.startsWith("opencode.db.incompatible-"))).toBe(true)
    expect(names).toContain("opencode-demo.db")
  })

  test("a database that is not there moves nothing, so the caller does not retry", async () => {
    const home = keep()
    rmSync(join(home, "opencode"), { recursive: true, force: true })
    process.env.XDG_DATA_HOME = home
    expect(await DatabaseRecovery.quarantine()).toEqual([])
  })

  test("reads the db column the CLI prints for itself", () => {
    const output = [
      "home       C:\\Users\\someone",
      "data       C:\\Users\\someone\\.local\\share\\opencode",
      "db         C:\\Users\\someone\\.local\\share\\opencode\\opencode-demo.db",
      "",
    ].join("\r\n")
    expect(DatabaseRecovery.parseDatabasePath(output)).toBe(
      "C:\\Users\\someone\\.local\\share\\opencode\\opencode-demo.db",
    )
    expect(DatabaseRecovery.parseDatabasePath("home  /home/x\n")).toBeUndefined()
  })
})
