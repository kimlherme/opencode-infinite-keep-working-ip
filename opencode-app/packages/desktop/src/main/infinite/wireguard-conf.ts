import { loadRustAddon } from "./rust-addon"

export type WireGuardConf = {
  interface: { privateKey: string; address: string[]; dns?: string[] }
  peers: { publicKey: string; endpoint: string; allowedIPs: string[]; presharedKey?: string; keepalive?: number }[]
}

export type ParseResult = { ok: true; conf: WireGuardConf } | { ok: false; errors: string[] }

const native = loadRustAddon<{ parseWireGuardConf(text: string): ParseResult }>("wireguard-conf-rs")

export function parseWireGuardConf(text: string): ParseResult {
  return native.parseWireGuardConf(text)
}
