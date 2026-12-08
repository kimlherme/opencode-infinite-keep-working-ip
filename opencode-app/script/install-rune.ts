#!/usr/bin/env bun
import { cp, mkdir, rm } from "node:fs/promises"
import { existsSync } from "node:fs"
import { spawnSync } from "node:child_process"
import path from "node:path"

if (process.platform !== "win32") {
  throw new Error("install-rune currently targets Windows per-user install")
}

const root = path.resolve(import.meta.dir, "..")
const stageDir = path.join(root, "dist", "rune")
if (!existsSync(path.join(stageDir, "opencode-desktop.exe"))) {
  throw new Error(`Missing ${path.join(stageDir, "opencode-desktop.exe")}; run 'bun run build:rune' first.`)
}

const localAppData = process.env.LOCALAPPDATA
const appData = process.env.APPDATA
const userProfile = process.env.USERPROFILE
if (!localAppData || !appData || !userProfile) {
  throw new Error("Missing LOCALAPPDATA / APPDATA / USERPROFILE environment variables")
}

const installDir = path.join(localAppData, "Programs", "OpenCode Rune")
const exePath = path.join(installDir, "opencode-desktop.exe")

// Stop only running copies from the Rune install directory before overwriting.
spawnSync(
  "powershell.exe",
  [
    "-NoProfile",
    "-Command",
    `Get-CimInstance Win32_Process -Filter "Name = 'opencode-desktop.exe'" | Where-Object { $_.ExecutablePath -eq '${exePath.replaceAll("'", "''")}' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }`,
  ],
  { stdio: "inherit" },
)

await mkdir(installDir, { recursive: true })
for (const entry of ["opencode-desktop.exe", "opencode-cli.exe", "opencode-cli.version", "provider-profile.json", "resources", "agents"]) {
  const src = path.join(stageDir, entry)
  const dest = path.join(installDir, entry)
  if (!existsSync(src)) continue
  await rm(dest, { recursive: true, force: true })
  await cp(src, dest, { recursive: true })
}

const startMenuLnk = path.join(appData, "Microsoft", "Windows", "Start Menu", "Programs", "OpenCode (Rune).lnk")
const desktopLnk = path.join(userProfile, "Desktop", "OpenCode (Rune).lnk")

const psShortcuts = [startMenuLnk, desktopLnk]
  .map(
    (lnk) => `
$s = $ws.CreateShortcut('${lnk.replaceAll("'", "''")}')
$s.TargetPath = '${exePath.replaceAll("'", "''")}'
$s.WorkingDirectory = '${installDir.replaceAll("'", "''")}'
$s.IconLocation = '${exePath.replaceAll("'", "''")},0'
$s.Description = 'OpenCode (Rune)'
$s.Save()`,
  )
  .join("\n")

const res = spawnSync("powershell.exe", ["-NoProfile", "-Command", `$ws = New-Object -ComObject WScript.Shell\n${psShortcuts}`], {
  stdio: "inherit",
})
if (res.status !== 0) {
  throw new Error(`Failed creating shortcuts (exit ${res.status})`)
}

console.log(`[install-rune] installed to ${installDir}`)
console.log(`[install-rune] Start Menu shortcut: ${startMenuLnk}`)
console.log(`[install-rune] Desktop shortcut: ${desktopLnk}`)
