# Glossary

| Original TS Term | Meaning | Rust Name |
|---|---|---|
| `Mode` | Active egress mode (`WARP`, `TOR`, `PROXY`, `SOCKS`, `MULLVAD`, `WINDSCRIBE`, `NONE`) | `Mode` enum / string |
| `Result` | Standard `{ ok, message, ip? }` action response | `ActionResult` struct |
| `WireGuardConf` | Parsed `[Interface]` and `[Peer]` sections from a `.conf` file | `WireGuardConf` |
| `Profile` (`warp-direct`) | Registered Cloudflare WARP WireGuard profile (`privateKey`, `address`, `address6`, `peerKey`, `endpoint`) | `WarpProfile` |
| `Burned` IPs | Expiring cache of used exit IPs (max 200, 24h TTL) | `BurnedIps` |
| `wireproxy` | Local userspace WireGuard-to-HTTP proxy binary | `tunnel_path()` / `wireproxy` |
| `provider-profile.json` | Bundled DeepAI & OmniRoute default definitions | `ProviderProfile` |
