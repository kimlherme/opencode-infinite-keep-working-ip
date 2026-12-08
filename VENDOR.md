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
| Last synced from | `06cf1569` (2026-12-03); three-way merge to `d17a7119` (2026-12-07) |
| Synced up to upstream | `d17a7119` (2026-12-07) |

Known gaps after the 2026-12-02 sync (present upstream, not carried over — re-check next sync):

- `Cargo.toml` / `Cargo.lock`: upstream added the `rune-drive` workspace member.
- `apps/desktop/pgo/{aarch64-apple-darwin,x86_64-pc-windows-msvc}.{profdata,txt}` (PGO profile binaries).
- `apps/desktop/src/session/events/mod.rs`, `apps/desktop/src/session/inbox/model.rs`,
  `apps/desktop/src/shell/view/composer.rs`, `apps/desktop/src/stories/timeline/tool_group.rs`.
- `crates/opencode-ui/src/popup/rows.rs`.
- `crates/session-view/src/{activity/event_row.rs, activity/label.rs, run_state.rs, timeline/mod.rs,
  tools/{error.rs,execute.rs,files.rs,mod.rs}, turns/{mod.rs,view.rs}}`.
- `docs/upstream-sync/{ledger.json,ledger.md}` (upstream's own bookkeeping, not this fork's).
- `scripts/cursor-allow.txt`.
- `ARCHITECTURE.md`.

## `opencode-app/` (everything except `rune/`)

Source: https://github.com/anomalyco/opencode, branch `dev`.

| | |
| --- | --- |
| First vendored | commit `2397e16c` (2026-11-16), upstream base `caf8d6a554` (2026-11-08, found by file hashes) |
| Last synced from | `upstream-sync-dec3` branch (three-way merge: base `a09228373`, fork, upstream `dev`) |
| Synced up to upstream | `ec988f5bc` (2026-12-03) |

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
