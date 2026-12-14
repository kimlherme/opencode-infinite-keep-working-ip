# Vendored code

Two folders under `opencode-app/` are plain copies of upstream repositories (no git submodule, no
git subtree metadata) with this fork's own changes on top. There is no stored link between them and
upstream, so every sync has so far meant finding the base commit by matching file hashes. This file
is that missing link: keep it updated so the next sync starts from a known point instead of
archaeology.

## `opencode-app/rune/`

Source: https://github.com/anomalyco/opencode-rune, branch `dev`.

| | |
| --- | --- |
| First vendored | commit `2397e16c` / `ebdec531` (2026-11-16 / 2026-11-30), base never recorded |
| Last synced from | `d17a7119` (2026-12-07); three-way merge to `101f32c85` (2026-12-12) |
| Synced up to upstream | `101f32c85` (2026-12-12) |

All upstream files through `101f32c85` were carried over in the 2026-12-12 three-way merge (including `rune-drive`, PGO profiles, `session/events/mod.rs`, `shell/view/composer.rs`, `opencode-ui/src/popup/rows.rs`, `session-view`, and `docs/upstream-sync`).

## `opencode-app/` (everything except `rune/`)

Source: https://github.com/anomalyco/opencode, branch `dev`.

| | |
| --- | --- |
| First vendored | commit `2397e16c` (2026-11-16), upstream base `caf8d6a554` (2026-11-08, found by file hashes) |
| Last synced from | `ec988f5bc` (2026-12-03); three-way merge to `ea5c2690` (2026-12-12) |
| Synced up to upstream | `ea5c2690` (2026-12-12) |

## Finding a base commit by hand

If this file is ever out of date, the trick that worked both times: pick a handful of anchor files
the fork is very unlikely to have touched (`LICENSE`, `.gitattributes`, `SECURITY.md`,
`THIRD_PARTY_NOTICES.md`, config files like `clippy.toml`/`stylua.toml`/`selene.toml`), then compare
blob hashes only — no need to fetch any blob content:

```sh
git rev-parse HEAD:opencode-app/rune/<path>                 # fork's current blob hash
git -C <upstream-clone> log --format=%H --follow -- <path>  # upstream's history of that path
git -C <upstream-clone> rev-parse <commit>:<path>            # that commit's blob hash
```

The newest upstream commit whose hash matches the fork's is the lower bound of the vendor window;
the next commit that changes the same path and no longer matches is the upper bound. A `git clone
--filter=blob:none` of upstream is enough for this — it keeps full commit/tree history without
downloading blob content, and only fetches the blobs you actually ask to see.

## What never gets vendored

`opencode-app/crates/infinite-core`, `opencode-app/crates/infinite-tokens`, and every call site that
wires them into `rune/` and `packages/` are this fork's own code. They don't exist upstream and a
sync should never need to touch them, beyond re-wiring them if upstream restructures the code they
plug into.
