# Documentation

Two desktop versions, one engine, one repository. Start with the version you run.

| Document | What it covers |
|---|---|
| [Rune version](versions/rune.md) | The native shell: install, the bottom bar, changing the IP, settings, presets, troubleshooting. |
| [Electron version](versions/electron.md) | The classic desktop and the terminal launchers: installers per platform, modes, recovery, file locations. |
| [Build from source](build.md) | Requirements and commands for both versions. |
| [Releases and update feeds](releases.md) | The two manifests, what they point at, and why they stay at the repository root. |
| [Repo map](repo-map.md) | Every top-level path and which version it belongs to. |

## The short version

- **Rune**: unzip and run; roughly 500 MB unpacked; native window; same modes and same recovery.
- **Electron**: an installer per platform plus the single-file terminal launchers; roughly 1.6 GB unpacked.
- **Engine**: shared. A recovery fix lands in both, because both call the same `infinite-core`.
