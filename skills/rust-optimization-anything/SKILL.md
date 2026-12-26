---
name: rust-optimization-anything
description: Safely optimize existing Rust codebases using the cross-platform `roa` CLI or MCP server (Doctor -> Scan -> Triage -> Baseline -> Optimize -> Gate/Rollback).
---

# rust-optimization-anything (`roa`)

Use this skill when optimizing an existing Rust project (including code ported by `rust-anything`) on Windows, Linux, or macOS without WSL or POSIX-only tooling.

`roa` is deterministic: it finds candidate optimization sites, takes Git-free backups, measures tests/build/binary/latency, and rolls back automatically on regression. **You (the AI agent)** provide the semantic judgment to separate necessary clones/locks from real hot-path waste.

## Workflow

1. **Check environment (`doctor`)**
   - CLI: `roa doctor --format json`
   - MCP: `roa_doctor()`
   - Zero-compiler tools (`roa_scan`, `roa_profile_suggest`, `roa_snapshot`, `roa_rollback`) always work; `roa_baseline` and `roa_gate` require `cargo`.

2. **Scan & prioritize**
   - Start small so context stays focused:
     - MCP: `roa_scan({ "path": ".", "min_severity": "high", "top": 25 })`
     - CLI: `roa scan . --min-severity high --top 25` (or `--out roa-rapor.md` for full Markdown report)
   - Also check `roa_profile_suggest({ "path": "." })` for `[profile.release]` tuning (`CARGO-001`..`CARGO-005`).
   - Focus on the **Top Hotspot Files** first.

3. **Triage carefully (avoid harmful edits)**
   - **Skip necessary clones/locks:** cheap `Arc`/`Rc`/channel/UI handles or thread-boundary moves that are required by ownership.
   - **Target genuine waste:** deep `String`/`Vec`/struct clones in loops (`ALLOC-001`), repeated `.to_string()`/`.to_owned()` (`STR-001`), `format!` in loops (`ALLOC-003`), missing `with_capacity` (`ALLOC-002`), mutex contention in loops (`LOCK-001`), runtime `Regex::new` (`COLL-001`), `O(n)` `.remove(0)` / `.chars().nth()` (`COLL-002`/`COLL-003`), unbuffered `File` I/O (`IO-002`).

4. **Baseline & safety snapshot**
   - Always record baseline before editing:
     - CLI: `roa baseline . [--bench-cmd "<cmd>"] [--runs 5]`
     - MCP: `roa_baseline({ "path": ".", "bench_cmd": "...", "runs": 5 })`
   - This automatically saves a restore snapshot under `.roa/snapshots/`.
   - For extra checkpoints between edits, use `roa snapshot . --label <name>` / `roa_snapshot`.

5. **Optimize one focused change at a time**
   - Keep edits minimal and idiomatic. Never alter public behavior or skip tests.

6. **Gate & Rollback**
   - CLI: `roa gate . --max-regression-pct 5.0 --auto-rollback`
   - MCP: `roa_gate({ "path": ".", "max_regression_pct": 5.0, "run_clippy": true, "auto_rollback": true })`
   - If the gate fails, `auto_rollback` restores the baseline snapshot automatically (and saves a `pre-rollback` safety snapshot first).
   - Manual restore anytime: `roa rollback . --list` and `roa rollback . [--id <snapshot_id>]` / `roa_rollback`.

## Cross-Platform Portability Workflow (Make It Run on Windows/Linux/macOS)

When a user pulls a Rust project onto Windows, Linux, or macOS and asks you to make it build and run:

1. **Diagnose the machine** — run `roa doctor` / `roa_doctor()` to inspect `cargo`, `rustc`, `clippy`, `link.exe`, `gcc`/`cc`, and `clang`. Follow any `hint` printed (for example, using `stable-x86_64-pc-windows-gnu` on Windows when MinGW `gcc` is installed without MSVC `link.exe`).
2. **Find OS blockers** — run `roa portability .` / `roa_portability({ "path": ".", "top": 25 })` to detect:
   - `PORT-001` / `PORT-002`: unguarded Unix-only or Windows-only APIs
   - `PORT-003`: hardcoded `sh`/`bash`/`cmd`/`powershell` invocations
   - `PORT-004`: hardcoded `/tmp/`, `/etc/`, `C:\...` paths
   - `PORT-005`: `HOME` or `USERPROFILE` without fallback
   - `PORT-006`: OS-only crates placed under unconditional `[dependencies]`
   - `PORT-007`: `openssl` / `openssl-sys` linker risks
3. **Backup before porting** — run `roa snapshot . --label pre-port` / `roa_snapshot`.
4. **Fix one blocker at a time** — add proper `#[cfg(unix)]` / `#[cfg(windows)]` guards, move OS-only crates into `[target.'cfg(...)'.dependencies]`, use `std::env::temp_dir()` / `PathBuf::join`, and prefer `rustls` over `openssl-sys` when possible.
5. **Verify** — run `cargo test` / `roa gate --auto-rollback` (or revert with `roa rollback` if a change breaks the build).
