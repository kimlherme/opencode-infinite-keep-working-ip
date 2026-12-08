import { expect, test } from "bun:test"
import { Schema } from "effect"
import { InfiniteCheckIp } from "../../shared/ipc-rpc/infinite"
import { wireResult } from "./ipc-result"

test("a Result without an IP drops the key so the IPC schema accepts it", () => {
  const result = wireResult({ ok: false, message: "connecting…", ip: undefined })
  expect("ip" in result).toBe(false)
  expect(() => Schema.encodeSync(InfiniteCheckIp.successSchema)(result)).not.toThrow()
})

test("a Result with an IP keeps it", () => {
  const result = wireResult({ ok: true, message: "", ip: "203.0.113.7" })
  expect(result.ip).toBe("203.0.113.7")
})
