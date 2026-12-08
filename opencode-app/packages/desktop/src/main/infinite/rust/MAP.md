# Infinite Extension Rust Port Map

Goal: Port the Infinite extension backend (`packages/desktop/src/main/infinite/*` + `packages/core/src/plugin/provider/deepai-machine.ts`) to Rust with `napi-rs` bindings (`--end-state bindings`).

Decisions: [DECISIONS.md](DECISIONS.md) | Terms: [GLOSSARY.md](GLOSSARY.md) | Plan: [plan.md](plan.md) | Measured: [PORT_MAP.md](PORT_MAP.md)

## Units

| Wave | Unit | Crate | Status | Gate / Diff / Tests |
|---|---|---|---|---|
| 0 | `wireguard-conf.ts` | `rust/wireguard-conf-rs` | done | Gate PASSED — 229/229 cases (100% coverage) |
| 0 | `vpn-clients.ts` | `rust/vpn-clients-rs` | done | Gate PASSED — 1077/1077 cases |
| 0 | `install.ts` | `rust/install-rs` | done | Gate PASSED — 671/671 cases |
| 0 | `providers.ts` | `rust/providers-rs` | done | Gate PASSED — 2/2 cases (`saveProviders`/`deepaiLogin` kept in TS) |
| 0 | `dictate.ts` | `rust/dictate-rs` | built & tested | Built `dictate_rs.node`, fmt/clippy/test pass (live Win+H hotkey not recorded) |
| 0 | `warp-direct.ts` | `rust/warp-direct-rs` | built & tested | Built `warp_direct_rs.node`, fmt/clippy/test pass (`waitReady` kept in TS) |
| 0 | `deepai-machine.ts` | `packages/core/src/plugin/provider/rust/deepai-machine-rs` | built & tested | Built `deepai_machine_rs.node`, 1/2 match (`rotate()` returns non-deterministic UUID v4) |
| 0 | `ipc-result.ts` | — | kept in TS | Generic JS object helper (`bridgeable: 0`) |
| 2 | `infinite.ts` | `rust/infinite-rs` | built & diffed | Built `infinite_rs.node`, fmt/clippy/test/size/api pass, 52/54 cases match (`lock()` returns numeric epoch vs JS closure) |
