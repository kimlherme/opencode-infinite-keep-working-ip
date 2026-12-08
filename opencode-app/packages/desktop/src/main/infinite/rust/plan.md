# Rust migration plan: infinite (TypeScript/JavaScript)

1 package, 9 source files (2417 lines), 14 test files, 0 UI files, grouped into 9 units.

| Ready | Caution | Blocked | Keep in source language |
| ---: | ---: | ---: | ---: |
| 7 | 2 | 0 | 0 |

## Start here

Best first ports: safe to port (readiness) and worth porting (loops and string work, tests, size).

| # | Unit | Lines | Priority | Readiness | Tests | Bridge | Main risks |
| ---: | --- | ---: | ---: | ---: | ---: | --- | --- |
| 1 | `wireguard-conf.ts` | 72 | 83 | 96 | 1 | napi-rs | String offsets and slicing (3); Insertion-ordered maps and object keys (1) |
| 2 | `install.ts` | 100 | 76 | 93 | 1 | napi-rs | String offsets and slicing (1); Async and promises (21); Exceptions (1) |
| 3 | `vpn-clients.ts` | 74 | 75 | 97 | 1 | napi-rs | Async and promises (10); Callback-shaped APIs (1); Clock and random numbers (1) |
| 4 | `route64.ts` | 118 | 74 | 95 | 1 | napi-rs | Async and promises (29) |
| 5 | `warp-direct.ts` | 229 | 69 | 76 | 1 | napi-rs | String offsets and slicing (2); Async and promises (18); Callback-shaped APIs (1) |
| 6 | `dictate.ts` | 20 | 60 | 100 | 0 | napi-rs | Async and promises (2) |
| 7 | `providers.ts` | 352 | 58 | 53 | 1 | napi-rs | String offsets and slicing (4); Regex features the `regex` crate lacks (1); Async and promises (57) |

### `wireguard-conf.ts`

72 lines in 1 file, wave 0, priority 83, readiness 96, bridge **napi-rs**.

- Leaf: imports no other unit.
- 1 test file imports it directly.
- String offsets and slicing x3: `wireguard-conf.ts:20`, `wireguard-conf.ts:38`, `wireguard-conf.ts:43`
- Insertion-ordered maps and object keys x1: `wireguard-conf.ts:40`

### `install.ts`

100 lines in 1 file, wave 0, priority 76, readiness 93, bridge **napi-rs**.

- Leaf: imports no other unit.
- 1 test file imports it directly.
- String offsets and slicing x1: `install.ts:53`
- Async and promises x21: `install.ts:16`, `install.ts:38`, `install.ts:43`
- Exceptions x1: `install.ts:65`

### `vpn-clients.ts`

74 lines in 1 file, wave 0, priority 75, readiness 97, bridge **napi-rs**.

- Leaf: imports no other unit.
- 1 test file imports it directly.
- Async and promises x10: `vpn-clients.ts:39`, `vpn-clients.ts:52`, `vpn-clients.ts:67`
- Callback-shaped APIs x1: `vpn-clients.ts:10`
- Clock and random numbers x1: `vpn-clients.ts:64`

### `route64.ts`

118 lines in 1 file, wave 1, priority 74, readiness 95, bridge **napi-rs**.

- Imports `wireguard-conf.ts`: port it first, or port them together.
- 1 test file imports it directly.
- Async and promises x29: `route64.ts:39`, `route64.ts:41`, `route64.ts:47`

### `warp-direct.ts`

229 lines in 1 file, wave 0, priority 69, readiness 76, bridge **napi-rs**.

- 1 npm dependency not in the crate table: check it by hand.
- Leaf: imports no other unit.
- 1 test file imports it directly.
- String offsets and slicing x2: `warp-direct.ts:162`, `warp-direct.ts:198`
- Async and promises x18: `warp-direct.ts:64`, `warp-direct.ts:67`, `warp-direct.ts:72`
- Callback-shaped APIs x1: `warp-direct.ts:279`
- Exceptions x10: `warp-direct.ts:110`, `warp-direct.ts:138`, `warp-direct.ts:161`
- Clock and random numbers x5: `warp-direct.ts:84`, `warp-direct.ts:149`, `warp-direct.ts:280`
- JSON round-trips x3: `warp-direct.ts:80`, `warp-direct.ts:139`, `warp-direct.ts:149`

## Order by package

Packages come after the workspace packages they use. Inside a package, port by wave: a unit's imports are in earlier waves.

### 1. infinite (`.`, node, 14 test files)

| Wave | Unit | Status | Lines | Readiness | Bridge | Main risks |
| ---: | --- | --- | ---: | ---: | --- | --- |
| 0 | `dictate.ts` | ready | 20 | 100 | napi-rs | Async and promises (2) |
| 0 | `ipc-result.ts` | caution | 6 | 100 | napi-rs | Dynamic typing (1) |
| 0 | `vpn-clients.ts` | ready | 74 | 97 | napi-rs | Async and promises (10); Callback-shaped APIs (1) |
| 0 | `wireguard-conf.ts` | ready | 72 | 96 | napi-rs | String offsets and slicing (3); Insertion-ordered maps and object keys (1) |
| 0 | `install.ts` | ready | 100 | 93 | napi-rs | String offsets and slicing (1); Async and promises (21) |
| 0 | `warp-direct.ts` | ready | 229 | 76 | napi-rs | String offsets and slicing (2); Async and promises (18) |
| 0 | `providers.ts` | ready | 352 | 53 | napi-rs | String offsets and slicing (4); Regex features the `regex` crate lacks (1) |
| 1 | `route64.ts` | ready | 118 | 95 | napi-rs | Async and promises (29) |
| 2 | `infinite.ts` | caution | 1446 | 0 | napi-rs | String offsets and slicing (26); Regex features the `regex` crate lacks (8) |

## npm dependencies

| Package | Units | Rust | Fit | Note |
| --- | ---: | --- | --- | --- |
| `electron` | 3 | ? | unknown |  |

## Risk guide

- **String offsets and slicing** (High): Rust slices strings at UTF-8 byte offsets that fall on character boundaries. Convert offsets from the source's indexing units as needed and test with non-ASCII text.
- **Regex features the `regex` crate lacks** (High): Lookaround, backreferences and the `y` flag are not in the `regex` crate. Use `fancy-regex` for those patterns, or rewrite them, and test them on non-ASCII text: `\w`, `\b` and case-insensitive matching differ between engines even where a pattern compiles. JS `/i` without `u` never matches a non-ASCII letter to an ASCII one, Rust `(?i)` does (`ſ` matches `s`, the Kelvin sign `K` matches `k`): write `(?i-u)` or compare with `eq_ignore_ascii_case`.
- **Dynamic typing** (Medium): Values whose shape is checked at runtime need an explicit Rust enum or `serde_json::Value`.
- **Insertion-ordered maps and object keys** (Medium): JS Map, Set and object keys keep insertion order. `HashMap` does not: use `indexmap` wherever order reaches output. With serde_json's `preserve_order`, `Map::remove` swaps the last key into the hole: use `shift_remove` for JS `delete`. Sort with `js::sort` when a comparator can return NaN: the order then depends on V8's algorithm.
- **Exceptions** (Low): Represent source exceptions with `Result`. Preserve the original exception type and message when errors cross the bridge.
- **Async and promises** (Medium): Promises become futures. Bridge with napi-rs `async fn` or `wasm-bindgen-futures`, or keep the async shell in JS and port the sync core.
- **Callback-shaped APIs** (Medium): Function-typed parameters and methods cross the bridge on every call. Keep boundaries coarse: pass data in, get data out.
- **Number semantics** (Low): JS numbers are f64; bitwise ops truncate to i32; parseInt is lenient. Pick Rust integer types deliberately. Printing differs: `${n}` gives `1e+21`, `1e-7` and `0` for -0 where Rust's `{}` does not, so use `js::number_to_string`. `Math.round` rounds halves up (-2.5 gives -2), Rust's `round` away from zero: use `js::math_round`. `toFixed` rounds exact halves up ((2.5).toFixed(0) is "3"), Rust's `{:.0}` to even.
- **JSON round-trips** (Low): JSON.stringify key order and number formatting must match `serde_json` output if the result is user-visible.
- **Clock and random numbers** (Low): Results that depend on the time or on random numbers differ on every run, so a plain recording cannot pin them down. Record with `record --pin-clock` (TS/JS with the napi bridge, Python): `Date.now()`, `new Date()` and `Math.random` (`time.time`, `datetime.now` and `random`) then return fixed values during record, diff and gate, and the port reads the same ones from `src/port/pinned.rs` (`now_ms()`, `random()`, a documented mulberry32). Or pass the time and the seed in as parameters.
- **Intl and locale-aware strings** (High): `Intl.Segmenter`, `Intl.Collator`, `normalize` and the `toLocale*` methods run on the engine's ICU data. ICU4X (`icu_segmenter`, `icu_collator`, `icu_normalizer`) covers them, but engines still differ at the edges: V8 splits a katakana compound such as "ドラゴンクエスト" with its CJK dictionary where ICU4X keeps it whole. Record CJK, Thai and accented inputs, and list a difference you accept in `known-diffs.jsonl`.
- **URL and encoding APIs** (Medium): `new URL` and `URLSearchParams` follow the WHATWG URL standard: the `url` crate does too (`host` with a default port dropped, IDNA to Punycode, `query_pairs` for `searchParams`). `atob` validates its input before decoding, `TextDecoder` replaces bad UTF-8 and drops a leading BOM, `btoa` takes Latin-1: port each exactly, and record malformed inputs.
