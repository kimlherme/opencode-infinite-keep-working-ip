import { afterEach, expect, mock, test } from "bun:test"
import { mkdtempSync } from "node:fs"
import os from "node:os"
import path from "node:path"
import { SidecarCredentials } from "../service/sidecar-credentials"

const userData = mkdtempSync(path.join(os.tmpdir(), "oc-probe-cleanup-"))
const electron = { app: { getPath: () => userData, once: () => undefined }, default: {} }
electron.default = electron
mock.module("electron", () => electron)
const { cleanupProbeSessions } = await import("./infinite")

const original = globalThis.fetch

afterEach(() => {
  globalThis.fetch = original
})

test("only sessions titled IP probe are deleted; real chats are left alone", async () => {
  SidecarCredentials.set({ url: "http://127.0.0.1:1234", password: "test" } as never)
  const calls: string[] = []
  globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = String(input)
    if (url.includes("/api/session?"))
      return new Response(JSON.stringify({ data: [{ id: "probe", title: "IP probe" }, { id: "real", title: "My chat" }] }), {
        status: 200,
        headers: { "content-type": "application/json" },
      })
    calls.push(`${init?.method ?? "GET"} ${url}`)
    return new Response(null, { status: 204 })
  }) as typeof fetch

  expect(await cleanupProbeSessions()).toBe(1)
  expect(calls).toEqual(["DELETE http://127.0.0.1:1234/api/session/probe"])
})
