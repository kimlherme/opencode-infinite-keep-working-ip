#!/usr/bin/env bun
import { spawnSync } from "node:child_process"
import { existsSync } from "node:fs"
import os from "node:os"
import path from "node:path"

const root = path.resolve(import.meta.dir, "..")
const args = process.argv.slice(2)
if (args.length === 0) {
  console.error("Usage: bun run script/cargo.ts <cargo args...>")
  process.exit(1)
}

const home = os.homedir()
const extraBins = [path.join(home, ".cargo", "bin"), path.join(home, ".bun", "bin")].filter((d) => existsSync(d))
const env: Record<string, string | undefined> = {
  ...process.env,
  PATH: [...extraBins, process.env.PATH ?? ""].filter(Boolean).join(path.delimiter),
}

const vcvarsCandidates = [
  "C:\\Program Files\\Microsoft Visual Studio\\18\\Community\\VC\\Auxiliary\\Build\\vcvars64.bat",
  "C:\\Program Files\\Microsoft Visual Studio\\18\\BuildTools\\VC\\Auxiliary\\Build\\vcvars64.bat",
  "C:\\Program Files (x86)\\Microsoft Visual Studio\\2022\\BuildTools\\VC\\Auxiliary\\Build\\vcvars64.bat",
  "C:\\Program Files\\Microsoft Visual Studio\\2022\\Community\\VC\\Auxiliary\\Build\\vcvars64.bat",
  "C:\\Program Files\\Microsoft Visual Studio\\2022\\Professional\\VC\\Auxiliary\\Build\\vcvars64.bat",
  "C:\\Program Files\\Microsoft Visual Studio\\2022\\Enterprise\\VC\\Auxiliary\\Build\\vcvars64.bat",
]

const vcvars = process.platform === "win32" ? vcvarsCandidates.find((p) => existsSync(p)) : undefined

if (vcvars) {
  const quotedArgs = args.map((a) => (/[\s"&|<>^]/.test(a) ? `"${a.replaceAll('"', '\\"')}"` : a)).join(" ")
  const cmd = `call "${vcvars}" >nul && cargo ${quotedArgs}`
  const res = spawnSync("cmd.exe", ["/d", "/s", "/c", `"${cmd}"`], {
    cwd: root,
    env,
    stdio: "inherit",
    windowsVerbatimArguments: true,
  })
  process.exit(res.status ?? 1)
} else {
  const res = spawnSync("cargo", args, { cwd: root, env, stdio: "inherit" })
  process.exit(res.status ?? 1)
}
