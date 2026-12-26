# rust-optimization-anything (`roa`)

**English** | [Türkçe](./README.tr.md)

A **100% pure-Rust, zero-external-dependency, cross-platform** CLI tool, MCP stdio server, and AI coding agent plugin for safely optimizing and porting Rust codebases.

Works natively on **Windows, Linux, and macOS** — no WSL, no `fork()`, and no POSIX shell assumptions. Built-in **English & Turkish (`--lang en|tr`)** output.

## Who Is This For?

1. **Rust developers & AI-assisted builders** who want faster, leaner Rust code with automated `baseline → optimize → gate/rollback` safety nets.
2. **Anyone getting an existing Rust project to run on Windows, Linux, or macOS** — `roa doctor` diagnoses missing linkers/toolchains and `roa portability` catches OS-specific blockers before you spend hours debugging builds.

## Install with Your AI Agent

Paste this repository link into **Antigravity, Claude Code, Cursor, or Codex** and say:

> *"Install `rust-optimization-anything` on yourself from https://github.com/osman-ARIK/rust-optimization-anything"*

Agent installation steps:
1. Run `./install.ps1` (Windows) or `sh ./install.sh` (Linux/macOS) — downloads the pre-built release binary from GitHub Releases with zero compiler needed (or builds locally if run inside a clone).
2. Register the MCP server from [`mcp_config.json`](./mcp_config.json) / [`.mcp.json`](./.mcp.json) (`command: "roa"`, `args: ["mcp"]`).
3. Load [`skills/rust-optimization-anything/SKILL.md`](./skills/rust-optimization-anything/SKILL.md) (or install this folder as an Antigravity plugin via [`plugin.json`](./plugin.json)).
4. Verify with `roa doctor` (or MCP tool `roa_doctor`).

## Quick Start (No Compiler Required)

Download the pre-built archive for your platform from [GitHub Releases](https://github.com/osman-ARIK/rust-optimization-anything/releases):
- **Windows:** Extract `roa-windows-x86_64.zip` and double-click `başlat.bat` (interactive TR/EN menu; zero Rust/GCC/Visual Studio required for `scan`, `portability`, `snapshot`, `rollback`, and `doctor`).
- **Linux:** Extract `roa-linux-x86_64.tar.gz` and run `./roa scan .`.
- **macOS (Apple Silicon):** Extract `roa-macos-aarch64.tar.gz` and run `./roa scan .`.

## Why `rust-optimization-anything`?

`rust-anything` helps migrate non-Rust code into Rust. Once your code is in Rust, **`rust-optimization-anything` (`roa`)** gives humans and AI agents a safe, repeatable optimization and porting loop:

1. **Doctor** — Verify OS/arch and whether `cargo`, `rustc`, `clippy`, linkers (`link.exe`/`gcc`/`clang`), and `git` are installed.
2. **Scan & Triage** — Detect hot-loop allocations (`ALLOC-001..004`, `STR-001`), mutex contention in loops (`LOCK-001`), uncached `Regex::new` (`COLL-001`), `O(n)` collection ops (`COLL-002`/`COLL-003`), I/O bottlenecks (`IO-001`/`IO-002`), and `[profile.release]` tuning (`CARGO-001..005`). Explicitly skips `Arc::clone`/`Rc::clone` and downgrades likely cheap handle clones to `LOW`.
3. **Portability** — Catch Windows/Linux/macOS blockers (`PORT-001`..`PORT-007`): unguarded OS APIs, hardcoded shells/paths/env vars, unconditional platform crates, and OpenSSL linker risks.
4. **Baseline & Snapshot** — Automatically saves a Git-free backup under `.roa/snapshots/` and records `.roa/baseline.json` with `cargo test` status, `--release` build time, binary sizes, optional cross-platform benchmark stats (`min`/`median`/`mean`/`p95`/`max`), and scan counts.
5. **Gate & Rollback** — Re-run tests, optional `cargo clippy --all-targets`, `--release` build, binary size diff, benchmark regression check, and scan delta. Use `--auto-rollback` or `roa rollback` anytime to restore your previous state (a `pre-rollback` safety snapshot is also created automatically).

## CLI Reference

```sh
# Switch output language (or set ROA_LANG=tr)
roa --lang tr doctor
roa --lang en scan .

# Check environment readiness
roa doctor
roa doctor --format json

# Scan a Rust project (clean default: top 25 + hotspot files + totals)
roa scan .
roa scan . --min-severity high --top 20
roa scan . --all
roa scan . --out roa-rapor.md
roa scan . --format json

# Scan for Windows/Linux/macOS portability blockers
roa portability .
roa portability . --all
roa portability . --out portability-report.md

# Capture a baseline snapshot (also saves a restore snapshot under .roa/snapshots/)
roa baseline .
roa baseline . --bench-cmd "./target/release/my-app --bench" --runs 7

# Verify optimizations against .roa/baseline.json (auto-rollback if gate fails)
roa gate .
roa gate . --max-regression-pct 5.0 --no-clippy --auto-rollback

# Manual snapshot & rollback (works with or without Git)
roa snapshot . --label before-refactor
roa rollback . --list
roa rollback .
roa rollback . --id <snapshot_id>

# Initialize default config (.roa/config.json)
roa init .

# Start the JSON-RPC 2.0 MCP server over stdio
roa mcp
```

## MCP Tools (8)

| Tool | Description | Compiler Needed? |
| --- | --- | :---: |
| `roa_doctor` | Check OS, arch, `cargo`, `rustc`, `clippy`, linkers (`link.exe`/`gcc`/`clang`), and `git` | No |
| `roa_scan` | Scan `.rs` sources & `Cargo.toml` (supports `min_severity`, `top`) | No |
| `roa_portability` | Detect Windows/Linux/macOS portability blockers (`PORT-001`..`PORT-007`) | No |
| `roa_profile_suggest` | Suggest tuned `[profile.release]` settings | No |
| `roa_snapshot` | Save a backup snapshot of `Cargo.toml`, `Cargo.lock`, and `.rs` files | No |
| `roa_rollback` | List snapshots or restore files (creates `pre-rollback` safety copy) | No |
| `roa_baseline` | Snapshot tests, build time, binary sizes, benchmark, and scan counts | Yes (`cargo`) |
| `roa_gate` | Verify optimizations vs `.roa/baseline.json` (supports `auto_rollback`) | Yes (`cargo`) |

## Build From Source

```sh
cargo build --release
```

The single native binary is emitted to:
- Windows: `target\release\roa.exe`
- Linux / macOS: `target/release/roa`

## License

[MIT License](./LICENSE) — Copyright (c) 2026 **Osman ARIK** ([osman-ARIK](https://github.com/osman-ARIK)). Free for personal and commercial use with attribution.
