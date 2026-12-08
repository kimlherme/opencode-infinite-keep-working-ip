import { describe, expect, test } from "bun:test"
import {
  DEFAULT_PRESETS,
  activePreset,
  activePresetId,
  parsePresets,
  readPresets,
  setActivePreset,
  withPreset,
  writePresets,
  type PresetStorage,
} from "./presets"

const fake = (): PresetStorage => {
  const values = new Map<string, string>()

  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => void values.set(key, value),
    removeItem: (key) => void values.delete(key),
  }
}

describe("parsePresets", () => {
  test("keeps well formed entries and drops the rest", () => {
    const raw = JSON.stringify([
      { id: "a", name: "A", text: "one" },
      { id: "a", name: "again", text: "duplicate id" },
      { id: "  ", name: "blank id", text: "nope" },
      { id: "b", name: "", text: "two" },
      { id: "c", name: "C", text: "   " },
      null,
      "text",
    ])

    expect(parsePresets(raw)).toEqual([
      { id: "a", name: "A", text: "one" },
      // An unnamed preset falls back to its id.
      { id: "b", name: "b", text: "two" },
    ])
  })

  test("reads nothing out of junk", () => {
    expect(parsePresets(null)).toEqual([])
    expect(parsePresets("")).toEqual([])
    expect(parsePresets("{")).toEqual([])
    expect(parsePresets(JSON.stringify({ id: "a", text: "one" }))).toEqual([])
  })
})

describe("storage", () => {
  test("falls back to the shipped list until one is saved", () => {
    const store = fake()

    expect(readPresets(store)).toEqual([...DEFAULT_PRESETS])

    writePresets([{ id: "mine", name: "Mine", text: "be brief" }], store)

    expect(readPresets(store)).toEqual([{ id: "mine", name: "Mine", text: "be brief" }])
  })

  test("skips storage that throws", () => {
    const store: PresetStorage = {
      getItem: () => {
        throw new Error("denied")
      },
      setItem: () => {
        throw new Error("denied")
      },
      removeItem: () => {},
    }

    expect(() => setActivePreset("direct", store)).toThrow()
  })
})

describe("active preset", () => {
  test("only resolves while the saved id still exists", () => {
    const store = fake()

    expect(activePresetId(store)).toBeNull()
    expect(activePreset(store)).toBeUndefined()

    setActivePreset("direct", store)

    expect(activePresetId(store)).toBe("direct")
    expect(activePreset(store)?.id).toBe("direct")

    writePresets([{ id: "other", name: "Other", text: "x" }], store)

    // The id outlived its preset, so nothing is sent and the picker shows none.
    expect(activePreset(store)).toBeUndefined()
  })

  test("clears when set to nothing", () => {
    const store = fake()

    setActivePreset("terse", store)
    setActivePreset(null, store)

    expect(activePresetId(store)).toBeNull()
  })
})

describe("withPreset", () => {
  test("prefixes the sent body and leaves the typed text alone", () => {
    expect(withPreset("ship it", { id: "a", name: "A", text: "Be terse.\n" })).toBe("Be terse.\n\nship it")
    expect(withPreset("ship it", undefined)).toBe("ship it")
    expect(withPreset("ship it", { id: "a", name: "A", text: "   " })).toBe("ship it")
  })
})
