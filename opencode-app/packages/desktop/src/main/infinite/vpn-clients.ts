import { loadRustAddon } from "./rust-addon"

export type Client = "MULLVAD" | "WINDSCRIBE"
type Output = { ok: boolean; out: string }
export type Runner = (exe: string, args: string[], timeout?: number) => Promise<Output>

const native = loadRustAddon<{
  clientName(client: Client): string
  installed(client: Client): Promise<boolean>
  pickLocation(client: Client, locations: string[], current?: string): string | undefined
  connectClient(client: Client, location?: string): Promise<{ ok: boolean; message: string }>
  disconnectClient(client: Client): Promise<{ ok: boolean; message: string }>
}>("vpn-clients-rs")

let customRunner: Runner | undefined
export function setRunner(next: Runner | undefined) {
  customRunner = next
}

export const clientName = (client: Client) => native.clientName(client)
export const installed = (client: Client) => native.installed(client)
export const pickLocation = (client: Client, locations: string[], current?: string) =>
  native.pickLocation(client, locations, current)

export async function connectClient(client: Client, location?: string) {
  if (customRunner && (await installed(client))) {
    const res = await customRunner(client, location ? [location] : [])
    return { ok: res.ok, message: res.out }
  }
  return native.connectClient(client, location)
}

export async function disconnectClient(client: Client) {
  if (customRunner && (await installed(client))) {
    const res = await customRunner(client, ["disconnect"])
    return { ok: res.ok, message: res.out }
  }
  return native.disconnectClient(client)
}
