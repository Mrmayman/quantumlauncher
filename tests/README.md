Command: `cargo run -p tests`

This downloads and launches every version of Minecraft from the version manifest,
skipping `-lwjgl3` retrofits. It scans for a window for `timeout` seconds.

By default every version is tested with vanilla, Fabric, Forge, NeoForge and Quilt.
Each version is tested with vanilla first, then with each loader that supports it.
Loaders are installed after the previous one is tested and uninstalled in the
background, so other versions keep launching in parallel.

Instances are downloaded in batches of `BATCH` at a time, and launched one at a
time as soon as they are ready. Successfully downloaded instances are reused on
the next run (a lockfile is kept in the instance directory until the download
finishes).

Download and launch errors are collected and printed at the end. The run stops
early if more than `BATCH` errors occur.

Cli Flags (optional):

- `--help`: See help message
- `--timeout <SECONDS>`: How long to wait for a window before giving up (default: 60).
  - Increase this for slower systems
- `--verbose`: See all the logs to diagnose issues
- `--redownload`: Redownload instances even if they were already downloaded
- `--loader <LOADERS>`: Comma separated list of loaders to test: `fabric`, `forge`,
  `neoforge`, `quilt`. Defaults to all of them. Use `--loader none` to test
  vanilla only. Vanilla is always tested as a baseline.
  - Forge and NeoForge only support a subset of versions; unsupported loaders are
    skipped for those versions without an install attempt. Fabric and Quilt are
    attempted on every version.
- **Selection**:
  - `--specific <VERSION>`: Only test one version from the manifest
  - `--only-lwjgl2`: Only test legacy LWJGL2-based versions (1.12.2 and below).
    Useful for less supported platforms like FreeBSD
  - `--only-lwjgl3`: Only test LWJGL3-based versions
  - `--offset <N>`: Skip the first `N` versions (after filtering)
  - `--limit <N>`: Only test `N` versions (after filtering)

Subcommands:

- `clean`: Delete all downloaded test files and print the freed space

# Supports

- Windows
- macOS
- Linux/FreeBSD (X11/XWayland)

# TODO

- Test different fabric backends
- Test OptiFine
