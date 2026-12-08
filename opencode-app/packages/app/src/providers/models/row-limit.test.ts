import { describe, expect, test } from "bun:test"
import { MODEL_DIALOG_ROW_LIMIT, cappedModelRows, visibleModelRows } from "./row-limit"

const models = Array.from({ length: MODEL_DIALOG_ROW_LIMIT + 25 }, (_, index) => `model-${index}`)

describe("visibleModelRows", () => {
  test("caps an unfiltered catalog", () => {
    expect(visibleModelRows(models, false)).toHaveLength(MODEL_DIALOG_ROW_LIMIT)
    expect(visibleModelRows(models, false)[0]).toBe("model-0")
  })

  test("keeps every match while searching", () => {
    expect(visibleModelRows(models, true)).toHaveLength(models.length)
  })

  test("returns a copy, so callers cannot mutate the source", () => {
    const visible = visibleModelRows(models, true)
    visible.pop()
    expect(models).toHaveLength(MODEL_DIALOG_ROW_LIMIT + 25)
  })
})

describe("cappedModelRows", () => {
  test("counts what the cap hides", () => {
    const visible = visibleModelRows(models, false)
    expect(cappedModelRows(models, visible)).toBe(25)
  })

  test("is zero once the search lifts the cap", () => {
    expect(cappedModelRows(models, visibleModelRows(models, true))).toBe(0)
  })
})