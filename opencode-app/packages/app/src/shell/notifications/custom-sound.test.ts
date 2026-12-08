import { beforeEach, describe, expect, test } from "bun:test"
import {
  channelOf,
  CustomSoundError,
  customId,
  customSoundUrl,
  getCustomSound,
  MAX_BYTES,
  removeCustomSound,
  storeCustomSound,
} from "./custom-sound"

const audio = (name: string, bytes: number, type = "audio/wav") =>
  new File([new Uint8Array(bytes)], name, { type })

beforeEach(() => localStorage.clear())

describe("ids", () => {
  test("builds and reads back one id per channel", () => {
    expect(customId("agent")).toBe("custom:agent")
    expect(channelOf("custom:errors")).toBe("errors")
  })

  test("ignores ids that are not a channel", () => {
    expect(channelOf("custom:nope")).toBeUndefined()
    expect(channelOf("bip-bop-01")).toBeUndefined()
    expect(channelOf(undefined)).toBeUndefined()
  })
})

describe("storeCustomSound", () => {
  test("keeps the file per channel and resolves it back from the stored id", async () => {
    const stored = await storeCustomSound("agent", audio("my-beep.wav", 8))

    expect(stored.name).toBe("my-beep.wav")
    expect(getCustomSound("agent")?.name).toBe("my-beep.wav")
    expect(getCustomSound("errors")).toBeUndefined()
    expect(customSoundUrl(customId("agent"))?.startsWith("data:audio/")).toBe(true)
  })

  test("refuses a file that is not audio and one over the cap", async () => {
    await expect(storeCustomSound("agent", new File(["x"], "notes.txt", { type: "text/plain" }))).rejects.toThrow(CustomSoundError)
    await expect(storeCustomSound("agent", audio("big.wav", MAX_BYTES + 1))).rejects.toThrow("under 2 MB")
  })

  test("removing one channel leaves the others alone", async () => {
    await storeCustomSound("agent", audio("a.wav", 4))
    await storeCustomSound("errors", audio("b.wav", 4))
    removeCustomSound("agent")

    expect(getCustomSound("agent")).toBeUndefined()
    expect(getCustomSound("errors")?.name).toBe("b.wav")
    expect(localStorage.getItem("opencode.infinite.custom-sounds")).toContain("b.wav")
  })
})

describe("customSoundUrl", () => {
  test("returns nothing for a bundled id or a channel with no file", async () => {
    expect(customSoundUrl("staplebops-01")).toBeUndefined()
    expect(customSoundUrl(customId("questions"))).toBeUndefined()

    await storeCustomSound("questions", audio("q.wav", 4))
    expect(customSoundUrl(customId("questions"))).toBeString()
  })
})
