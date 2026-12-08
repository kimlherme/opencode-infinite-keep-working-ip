import { describe, expect, test } from "bun:test"
import { plainNetworkError } from "./to-session-error"

describe("plainNetworkError", () => {
  test("refused, reset, dns and timeout read like a sentence", () => {
    expect(plainNetworkError("ECONNREFUSED: Unable to connect. Is the computer able to access the url?")).toContain("connection was refused")
    expect(plainNetworkError("ECONNRESET: The socket connection was closed unexpectedly")).toContain("dropped")
    expect(plainNetworkError("getaddrinfo ENOTFOUND api.opencode.ai")).toContain("could not be resolved")
    expect(plainNetworkError("fetch failed: ETIMEDOUT")).toContain("did not answer in time")
  })

  test("a message it does not know is left alone", () => {
    expect(plainNetworkError("Something else entirely")).toBe("Something else entirely")
  })
})
