// The launcher and the WARP/Tor/gate modes own a set of loopback proxy ports. They belong to the CLI child, which
// receives them explicitly from Infinite; letting them reach the Electron main process makes update checks and the
// CLI download use a tunnel that is not up yet at startup (`ECONNREFUSED 127.0.0.1:40000`).
const MANAGED_PROXY_PORT = /^(40000|40001|18118|18119|18120|19050)$/
const PROXY_VARIABLES = ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy", "ALL_PROXY", "all_proxy"] as const

/** Removes only loopback proxies this app owns; a corporate or unrelated local proxy is left alone. */
export function dropManagedProxyFromControlPlane(env: NodeJS.ProcessEnv = process.env) {
  const dropped: string[] = []
  for (const name of PROXY_VARIABLES) {
    const value = env[name]
    if (!value || !URL.canParse(value)) continue
    const url = new URL(value)
    const loopback = url.hostname === "127.0.0.1" || url.hostname === "localhost" || url.hostname === "::1"
    if (!loopback || !MANAGED_PROXY_PORT.test(url.port)) continue
    delete env[name]
    dropped.push(name)
  }
  return dropped
}
