/**
 * Prompt presets: saved text a message is sent with, chosen with /preset.
 * The text goes to the model while the transcript keeps what the user typed, so a
 * preset behaves like a per-message system prompt instead of a visible banner.
 * The list lives in localStorage: the app runs in a browser or in the Rune webview.
 */

export type PromptPreset = {
  id: string
  name: string
  text: string
}

/** The part of Storage the presets use, so tests can pass a fake. */
export type PresetStorage = {
  getItem(key: string): string | null
  setItem(key: string, value: string): void
  removeItem(key: string): void
}

const PRESETS_KEY = "opencode.presets.v1"
const ACTIVE_KEY = "opencode.presets.active.v1"

/** Shipped tone rules. Any other text can be added from the picker. */
export const DEFAULT_PRESETS: readonly PromptPreset[] = [
  {
    id: "direct",
    name: "No hedging",
    text: "Answer directly. No preamble, no recap, no disclaimers. If something cannot be done, say so in one line and stop.",
  },
  {
    id: "terse",
    name: "Terse",
    text: "Answer in the fewest words that still carry the meaning. Skip introductions and closing offers.",
  },
  {
    id: "code-first",
    name: "Code first",
    text: "Lead with the code, then at most three lines on what to watch. Do not restate the request.",
  },
]

const clean = (id: unknown, name: unknown, text: unknown): PromptPreset | undefined => {
  if (typeof id !== "string" || !id.trim()) return
  if (typeof text !== "string" || !text.trim()) return

  return {
    id: id.trim(),
    // A preset without a name is still usable: its id reads well enough in the list.
    name: typeof name === "string" && name.trim() ? name.trim() : id.trim(),
    text,
  }
}

/** Reads a stored list, dropping anything malformed and any repeated id. */
export function parsePresets(raw: string | null): PromptPreset[] {
  if (!raw) return []

  let value: unknown
  try {
    value = JSON.parse(raw)
  } catch {
    return []
  }

  if (!Array.isArray(value)) return []

  const seen = new Set<string>()

  return value.flatMap((item) => {
    if (typeof item !== "object" || item === null) return []

    const record = item as Record<string, unknown>
    const preset = clean(record.id, record.name, record.text)

    if (!preset || seen.has(preset.id)) return []

    seen.add(preset.id)

    return [preset]
  })
}

function storage(): PresetStorage | undefined {
  try {
    return typeof localStorage === "undefined" ? undefined : localStorage
  } catch {
    // A webview with storage disabled still gets the shipped list, just no persistence.
    return undefined
  }
}

export function readPresets(store: PresetStorage | undefined = storage()): PromptPreset[] {
  const stored = parsePresets(store?.getItem(PRESETS_KEY) ?? null)

  return stored.length ? stored : [...DEFAULT_PRESETS]
}

export function writePresets(presets: readonly PromptPreset[], store: PresetStorage | undefined = storage()) {
  const value = presets.flatMap((preset) => clean(preset.id, preset.name, preset.text) ?? [])

  store?.setItem(PRESETS_KEY, JSON.stringify(value))
}

export function activePresetId(store: PresetStorage | undefined = storage()) {
  return store?.getItem(ACTIVE_KEY) || null
}

export function setActivePreset(id: string | null, store: PresetStorage | undefined = storage()) {
  if (id) return void store?.setItem(ACTIVE_KEY, id)

  store?.removeItem(ACTIVE_KEY)
}

/** The preset every message is sent with, when one is on and still exists. */
export function activePreset(store: PresetStorage | undefined = storage()) {
  const id = activePresetId(store)

  if (!id) return

  return readPresets(store).find((preset) => preset.id === id)
}

/**
 * The body a message is prefixed with. Plain text rather than a system message:
 * every provider in the catalog accepts it, and a session reload keeps it.
 */
export function withPreset(text: string, preset?: PromptPreset | null) {
  const body = preset?.text.trim()

  return body ? `${body}\n\n${text}` : text
}
