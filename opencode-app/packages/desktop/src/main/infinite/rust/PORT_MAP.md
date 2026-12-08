# Port map: infinite

8 of 9 units have a Rust port; no original changed since it was recorded.

## Ports

| Unit | Crate | In Rust | Kept in the original | Cases | Last diff | Original |
| --- | --- | --- | --- | ---: | ---: | --- |
| `dictate.ts` | `rust/dictate-rs` | `voiceTyping` | - | 0 | not run | unchanged |
| `infinite.ts` | `rust/infinite-rs` | `getOptions`, `burnedExpired`, `clearBurned`, `parseSocks`, `fetchList`, `setOptions`, `getMode`, `setMode`, `proxyEnv`, `serviceEnv`, `prepareMode`, `rotate`, `applyMode`, `leaveMode`, `checkIp`, `lock`, `forceUnlock`, `lockHolder`, `rotateOnly`, `probeIp`, `cleanupProbeSessions`, `huntIp`, `autoStatus`, `limitRetry`, `limitSession`, `sessionModel`, `findTrailingBarrenResumeId`, `resumeSession`, `decide` | `proxyGate`, `cleanTrailingRetries`, `startWatch` | 54 | 52/54 | unchanged |
| `install.ts` | `rust/install-rs` | `installed`, `plan`, `install` | - | 671 | 671/671 | unchanged |
| `providers.ts` | `rust/providers-rs` | `ensureProviders`, `providerStatus` | `deepaiLogin`, `saveProviders` | 2 | 2/2 | unchanged |
| `vpn-clients.ts` | `rust/vpn-clients-rs` | `clientName`, `installed`, `pickLocation`, `connectClient`, `disconnectClient` | `setRunner` | 1077 | 1077/1077 | unchanged |
| `warp-direct.ts` | `rust/warp-direct-rs` | `tunnelPath`, `available`, `portOf`, `register`, `config`, `forget`, `profile`, `stop`, `start`, `rotate` | `waitReady` | 0 | not run | unchanged |
| `wireguard-conf.ts` | `rust/wireguard-conf-rs` | `parseWireGuardConf` | - | 229 | 229/229 | unchanged |

## Not ported yet

In the order `analyze` suggests.

| Unit | Status | Lines | Exports | Readiness |
| --- | --- | ---: | ---: | ---: |
| `ipc-result.ts` | caution | 6 | 1 | 100 |

Regenerate with `rust-anything map --write`. Commit this file: when the original changes upstream, the next map marks every port whose recording it outdated.
