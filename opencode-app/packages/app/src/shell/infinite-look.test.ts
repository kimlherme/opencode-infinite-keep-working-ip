import { afterEach, describe, expect, test } from "bun:test"
import { STICKY_FILLS, paintStickyFills } from "./infinite-look"

describe("paintStickyFills", () => {
  afterEach(() => paintStickyFills(false))

  test("every selector parses", () => {
    for (const selector of STICKY_FILLS) expect(() => document.querySelector(selector)).not.toThrow()
  })

  test("a see-through window clears the sticky header fills once, a solid one puts them back", () => {
    paintStickyFills(true)
    paintStickyFills(true)
    const styles = document.querySelectorAll("#infinite-sticky-look")
    expect(styles.length).toBe(1)
    expect(styles[0]!.textContent).toContain('[data-slot="session-turn-diffs-header"]')
    paintStickyFills(false)
    expect(document.getElementById("infinite-sticky-look")).toBeNull()
  })
})
