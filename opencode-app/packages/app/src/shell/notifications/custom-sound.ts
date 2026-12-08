// Custom notification sounds: the bundled set is fixed, so a channel can point at a file the user picked instead.
// The file is kept as a data URL in this app's local storage, the same place the background picture lives, so it
// survives restarts without touching the settings schema the rest of the app shares.

export type Channel = "agent" | "permissions" | "questions" | "errors"
export type CustomSound = { readonly name: string; readonly url: string }

const KEY = "opencode.infinite.custom-sounds"
// A data URL costs a third more than the file, and local storage is a few megabytes wide.
export const MAX_BYTES = 2 * 1024 * 1024

/** The id a settings field stores to mean "the file this channel holds", one per channel. */
export function customId(channel: Channel) {
  return `custom:${channel}`
}

export function channelOf(id: string | undefined): Channel | undefined {
  if (!id?.startsWith("custom:")) return undefined
  const channel = id.slice("custom:".length)
  return channel === "agent" || channel === "permissions" || channel === "questions" || channel === "errors"
    ? channel
    : undefined
}

type Slots = Partial<Record<Channel, CustomSound>>

function read(): Slots {
  try {
    const parsed = JSON.parse(localStorage.getItem(KEY) ?? "null") as unknown
    if (!parsed || typeof parsed !== "object") return {}
    const slots: Slots = {}
    for (const channel of ["agent", "permissions", "questions", "errors"] as const) {
      const slot = (parsed as Record<string, unknown>)[channel] as { name?: unknown; url?: unknown } | undefined
      if (typeof slot?.name === "string" && typeof slot.url === "string" && slot.url.startsWith("data:audio/"))
        slots[channel] = { name: slot.name, url: slot.url }
    }
    return slots
  } catch {
    return {}
  }
}

function write(slots: Slots) {
  try {
    localStorage.setItem(KEY, JSON.stringify(slots))
    return true
  } catch {
    // Quota: the caller reports it instead of pretending the file was kept.
    return false
  }
}

export function getCustomSound(channel: Channel): CustomSound | undefined {
  return read()[channel]
}

/** The data URL behind a `custom:<channel>` id, if that channel has a file and the id names it. */
export function customSoundUrl(id: string | undefined): string | undefined {
  const channel = channelOf(id)
  return channel ? getCustomSound(channel)?.url : undefined
}

export class CustomSoundError extends Error {}

/** Accepts any audio file the browser can decode. Throws CustomSoundError with a message meant for the window. */
export async function storeCustomSound(channel: Channel, file: File): Promise<CustomSound> {
  if (!file.type.startsWith("audio/")) throw new CustomSoundError("That file is not audio.")
  if (file.size > MAX_BYTES) throw new CustomSoundError(`Pick a file under ${Math.round(MAX_BYTES / 1024 / 1024)} MB.`)

  const url = await toDataUrl(file)
  const sound = { name: file.name, url }

  if (!write({ ...read(), [channel]: sound })) throw new CustomSoundError("No room left to keep that file. Pick a smaller one.")

  return sound
}

export function removeCustomSound(channel: Channel) {
  const slots = read()
  delete slots[channel]
  write(slots)
}

/** FileReader does the base64 encoding; the chunked loop keeps a 2 MB file from blowing the argument limit. */
function toDataUrl(file: File) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    reader.onerror = () => reject(new CustomSoundError("That file could not be read."))
    reader.onload = () => {
      const result = reader.result
      if (typeof result === "string" && result.startsWith("data:")) resolve(result)
      else reject(new CustomSoundError("That file could not be read."))
    }
    reader.readAsDataURL(file)
  })
}
