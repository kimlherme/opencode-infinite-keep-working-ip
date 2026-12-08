import { expect, mock, test } from "bun:test"
import { createServer, type Server } from "node:net"

// warp-direct imports Electron for its data folder; this test only exercises the readiness probe.
const electron = { app: { getPath: () => ".", once: () => undefined } }
mock.module("electron", () => ({ ...electron, default: electron }))

const { waitReady } = await import("./warp-direct")

const listen = (answer: string | undefined) =>
  new Promise<{ server: Server; port: number }>((resolve) => {
    const server = createServer((socket) => {
      if (answer === undefined) return
      socket.once("data", () => socket.end(answer))
    })
    server.listen(0, "127.0.0.1", () => resolve({ server, port: (server.address() as { port: number }).port }))
  })

test("ready returns as soon as the proxy completes a CONNECT", async () => {
  const { server, port } = await listen("HTTP/1.1 200 Connection Established\r\n\r\n")
  const started = Date.now()
  try {
    expect(await waitReady(port, () => true, 2_000)).toBe(true)
    // The old fixed wait was 6 s; the handshake itself is the first moment it can be used.
    expect(Date.now() - started).toBeLessThan(1_000)
  } finally {
    server.close()
  }
})

test("a listener that never answers a CONNECT does not count as ready", async () => {
  const { server, port } = await listen(undefined)
  try {
    expect(await waitReady(port, () => true, 700)).toBe(false)
  } finally {
    server.close()
  }
})

test("a missing tunnel gives up at the timeout instead of waiting forever", async () => {
  const started = Date.now()
  expect(await waitReady(1, () => true, 250)).toBe(false)
  expect(Date.now() - started).toBeLessThan(1_000)
})

test("a tunnel process that died is reported as stopped", async () => {
  expect(waitReady(1, () => false, 1_000)).rejects.toThrow("stopped as soon as it started")
})
