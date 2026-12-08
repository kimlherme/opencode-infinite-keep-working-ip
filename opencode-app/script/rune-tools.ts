import { cp, mkdir } from "node:fs/promises"
import { existsSync } from "node:fs"
import path from "node:path"

export type RuneToolCopy = { from: string; to: string }

export type RuneToolPlan = { copies: RuneToolCopy[]; missing: string[] }

// Tor and the WARP tunnel ship beside the app as plain binaries: the engine looks for
// <exe dir>/resources/tor/Tor/tor.exe and <exe dir>/resources/bin/wireproxy[.exe].
// The Electron package stages them through electron-builder.config.ts; the Rune package copies the
// target platform's helpers itself, or Tor and built-in WARP fail at connect time with "missing from this build".
export function runeToolPlan(platform: NodeJS.Platform, resources: string, arch: string): RuneToolPlan {
  const copies: RuneToolCopy[] = []
  const missing: string[] = []

  // Windows gets the portable Tor because there is no distribution package to borrow. Linux and macOS
  // use the system Tor and tell the user how to install it instead.
  if (platform === "win32") {
    const tor = path.join(resources, "tor", "Tor", "tor.exe")
    if (existsSync(tor)) copies.push({ from: path.join(resources, "tor"), to: "tor" })
    else missing.push(tor)
  }

  // Psiphon and Lantern are not shipped: the engine runs a core the user installs
  // (%LOCALAPPDATA%\Programs\{Psiphon3,Lantern}, PATH or OPENCODE_{PSIPHON,LANTERN}_CORE).
  const tools =
    platform === "win32"
      ? ["wireproxy.exe"]
      : platform === "linux"
        ? ["wireproxy-linux-" + arch]
        : ["wireproxy-darwin-" + arch]
  const absent = tools.map((tool) => path.join(resources, "bin", tool)).filter((file) => !existsSync(file))
  // Only this platform's helpers: the bin folder also holds every other OS/arch build.
  if (absent.length === 0) copies.push(...tools.map((tool) => ({ from: path.join(resources, "bin", tool), to: path.join("bin", tool) })))
  else missing.push(...absent)

  return { copies, missing }
}

export async function stageRuneTools(options: {
  outDir: string
  resources: string
  platform?: NodeJS.Platform
  arch?: string
  // The edit-run loop stays usable on a machine that never downloaded the tools; a package does not.
  requireTools: boolean
}) {
  const platform = options.platform ?? process.platform
  const arch = options.arch ?? process.arch
  const plan = runeToolPlan(platform, options.resources, arch)

  if (plan.missing.length > 0) {
    const list = plan.missing.map((file) => "  " + file).join("\n")
    const message =
      "[build-rune] Tor/WARP tooling is missing:\n" +
      list +
      "\nPlace it there (the Electron package uses the same files) or the package ships without Tor and WARP."
    if (options.requireTools) throw new Error(message)
    console.warn(message)
  }

  for (const copy of plan.copies) {
    const to = path.join(options.outDir, "resources", copy.to)
    await mkdir(path.dirname(to), { recursive: true })
    await cp(copy.from, to, { recursive: true })
    console.log("[build-rune] staged resources/" + copy.to)
  }
}