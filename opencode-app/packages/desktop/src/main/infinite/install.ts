import { loadRustAddon } from "./rust-addon"

export type Tool = "WARP" | "WIREGUARD"

const native = loadRustAddon<{
  installed(tool: Tool): Promise<boolean>
  plan(tool: Tool): Promise<{ installed: true } | { installed: false; url: string; publisher: string }>
  install(tool: Tool, confirmed: boolean): Promise<{ ok: boolean; message: string }>
}>("install-rs")

export const installed = (tool: Tool) => native.installed(tool)
export const plan = (tool: Tool) => native.plan(tool)
export const install = (tool: Tool, confirmed: boolean) => native.install(tool, confirmed)
