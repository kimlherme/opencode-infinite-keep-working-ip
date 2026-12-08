import { describe, expect, test } from "bun:test"
import { quickCompactDisabled } from "./quick-compact"

describe("quickCompactDisabled", () => {
  test("enables the button once the session can compact", () => {
    expect(quickCompactDisabled({ canCompact: true, recovering: false })).toBe(false)
  })

  test("keeps the button disabled while the session cannot compact", () => {
    expect(quickCompactDisabled({ canCompact: false, recovering: false })).toBe(true)
  })

  test("keeps the button disabled while the composer is recovering", () => {
    expect(quickCompactDisabled({ canCompact: true, recovering: true })).toBe(true)
    expect(quickCompactDisabled({ canCompact: false, recovering: true })).toBe(true)
  })
})
