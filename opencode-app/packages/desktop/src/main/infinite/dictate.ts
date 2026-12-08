import { loadRustAddon } from "./rust-addon"

const native = loadRustAddon<{
  voiceTyping(): { ok: boolean; message: string }
}>("dictate-rs")

export function voiceTyping(): Promise<{ ok: boolean; message: string }> {
  return Promise.resolve(native.voiceTyping())
}
