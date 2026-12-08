import { describe, expect, test } from "bun:test"
import { dropManagedProxyFromControlPlane } from "./proxy-environment"

describe("dropManagedProxyFromControlPlane", () => {
  test("removes the loopback ports the launcher and Infinite modes own", () => {
    const env: NodeJS.ProcessEnv = {
      HTTP_PROXY: "http://127.0.0.1:40000",
      HTTPS_PROXY: "http://localhost:40001",
      http_proxy: "http://127.0.0.1:18120",
      ALL_PROXY: "http://127.0.0.1:19050",
    }

    expect(dropManagedProxyFromControlPlane(env)).toEqual(["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "ALL_PROXY"])
    expect(env.HTTP_PROXY).toBeUndefined()
    expect(env.ALL_PROXY).toBeUndefined()
  })

  test("keeps a corporate proxy and an unrelated loopback proxy", () => {
    const env: NodeJS.ProcessEnv = {
      HTTPS_PROXY: "http://proxy.corp:3128",
      HTTP_PROXY: "http://127.0.0.1:8080",
      ALL_PROXY: "socks5://127.0.0.1:1080",
    }

    expect(dropManagedProxyFromControlPlane(env)).toEqual([])
    expect(env.HTTPS_PROXY).toBe("http://proxy.corp:3128")
    expect(env.HTTP_PROXY).toBe("http://127.0.0.1:8080")
  })
})
