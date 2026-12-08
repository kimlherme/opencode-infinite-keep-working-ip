# Decisions

## ADR-001: Extension-only scope
Status: accepted (2026-11-29)
Context: User requested converting only the Infinite extension loaded into OpenCode Desktop, not the full 35-package `opencode-app` monorepo or standalone shell launchers.
Decision: Port the backend core in `packages/desktop/src/main/infinite/` (9 modules) plus `packages/core/src/plugin/provider/deepai-machine.ts`, keeping SolidJS renderer UI (`packages/app/src/shell/infinite-*.tsx`) and Electron IPC wiring (`packages/desktop/src/main/ipc-handlers/infinite.ts`) in TypeScript.
Consequences: UI stays in SolidJS; all core networking, tunnel management, provider setup, and rotation logic moves to Rust crates.

## ADR-002: Native Node N-API bindings end state
Status: accepted (2026-11-29)
Context: Electron main process imports `main/infinite/*` as TypeScript modules.
Decision: Bridge every unit with `--end-state bindings` (napi-rs `.node` native addons via `rust-anything`) so Electron main process keeps its existing module API surface.
Consequences: Builds produce `x86_64-pc-windows-msvc` `.node` artifacts loadable directly by Node/Electron; async JS/Node APIs and callbacks stay aligned with `napi-rs` boundaries.

## ADR-003: Targets and toolchain
Status: accepted (2026-11-29)
Context: Host OS is Windows x64 with MSVC 14.51 (VS 18 Build Tools), Rust 1.100.1 (`stable-x86_64-pc-windows-msvc`), Node v26.13.1, Bun v1.4.5, and `rust-anything 5.0.2`.
Decision: Primary target is `x86_64-pc-windows-msvc`, preserving cross-platform `cfg(target_os = ...)` branches (`windows`, `macos`, `linux`) from the TypeScript original.
Consequences: Builds run inside `vcvars64.bat` environment on Windows and pass `rust-anything gate`.

## ADR-004: Equivalence bar
Status: accepted (2026-11-29)
Context: Pure functions and parsers must match JS semantics (UTF-16 offsets, JS `Number`, insertion-ordered objects, `undefined` markers).
Decision: All pure/recordable units must pass `rust-anything diff` (N/N cases) and `rust-anything gate`; integration units using `electron` or OS processes additionally keep unit tests and behavioral parity verified by `cargo test` and `bun test`.
Consequences: `serde_json` uses `preserve_order`; regexes without `u` preserve ASCII-only character classes where JS omits the `u` flag.
