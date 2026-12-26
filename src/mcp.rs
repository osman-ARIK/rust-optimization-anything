use crate::baseline::{capture_baseline, load_config, run_gate};
use crate::json::JsonValue;
use crate::portability::{portability_to_json, scan_portability};
use crate::runner::run_doctor;
use crate::scanner::{scan_project, suggest_release_profile, FormatOptions, Severity};
use crate::snapshot::{create_snapshot, list_snapshots, rollback_snapshot};
use std::io::{self, BufRead, Write};
use std::path::Path;

const PROTOCOL_VERSION: &str = "2024-11-05";
const SERVER_NAME: &str = "rust-optimization-anything";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Runs the newline-delimited JSON-RPC 2.0 MCP server on stdin/stdout.
/// All diagnostics go to stderr so stdout carries strictly JSON-RPC frames.
pub fn run_stdio_server() -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    eprintln!("[{}] MCP stdio server ready (v{})", SERVER_NAME, SERVER_VERSION);

    for line_res in stdin.lock().lines() {
        let line = line_res.map_err(|e| format!("Failed reading stdin: {}", e))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(reply) = handle_message(trimmed) {
            writeln!(out, "{}", reply)
                .and_then(|_| out.flush())
                .map_err(|e| format!("Failed writing stdout: {}", e))?;
        }
    }
    Ok(())
}

/// Handles a single JSON-RPC 2.0 message line.
/// Returns `None` for notifications that expect no response.
pub fn handle_message(line: &str) -> Option<String> {
    let msg = match JsonValue::parse(line) {
        Ok(v) => v,
        Err(e) => {
            return Some(jsonrpc_error(JsonValue::Null, -32700, &format!("Parse error: {}", e)));
        }
    };

    let id = msg.get("id").cloned();
    let method = match msg.get("method").and_then(|v| v.as_str()) {
        Some(m) => m,
        None => {
            return id.map(|req_id| jsonrpc_error(req_id, -32600, "Invalid Request: missing method"));
        }
    };
    let params = msg.get("params");

    // Notifications (no id) do not get a response.
    if method.starts_with("notifications/") || id.is_none() {
        return None;
    }
    let req_id = id.unwrap();

    match method {
        "initialize" => {
            let result = JsonValue::obj(vec![
                ("protocolVersion", JsonValue::String(PROTOCOL_VERSION.to_string())),
                ("capabilities", JsonValue::obj(vec![("tools", JsonValue::obj(vec![]))])),
                (
                    "serverInfo",
                    JsonValue::obj(vec![
                        ("name", JsonValue::String(SERVER_NAME.to_string())),
                        ("version", JsonValue::String(SERVER_VERSION.to_string())),
                    ]),
                ),
            ]);
            Some(jsonrpc_result(req_id, result))
        }
        "ping" => Some(jsonrpc_result(req_id, JsonValue::obj(vec![]))),
        "tools/list" => Some(jsonrpc_result(req_id, tools_list_result())),
        "tools/call" => {
            let call_res = handle_tool_call(params);
            match call_res {
                Ok(val) => Some(jsonrpc_result(req_id, val)),
                Err(err_text) => {
                    let is_err_result = JsonValue::obj(vec![
                        ("isError", JsonValue::Bool(true)),
                        (
                            "content",
                            JsonValue::Array(vec![JsonValue::obj(vec![
                                ("type", JsonValue::String("text".to_string())),
                                ("text", JsonValue::String(err_text)),
                            ])]),
                        ),
                    ]);
                    Some(jsonrpc_result(req_id, is_err_result))
                }
            }
        }
        other => Some(jsonrpc_error(
            req_id,
            -32601,
            &format!("Method not found: {}", other),
        )),
    }
}

fn handle_tool_call(params: Option<&JsonValue>) -> Result<JsonValue, String> {
    let params = params.ok_or_else(|| "Missing params for tools/call".to_string())?;
    let name = params
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing tool name".to_string())?;
    let args = params.get("arguments");

    let path_str = args
        .and_then(|a| a.get("path"))
        .and_then(|v| v.as_str())
        .unwrap_or(".");
    let project_dir = Path::new(path_str);

    let payload = match name {
        "roa_scan" => {
            let report = scan_project(project_dir)?;
            let min_severity = match args.and_then(|a| a.get("min_severity")).and_then(|v| v.as_str()) {
                Some(s) => Some(Severity::parse(s)?),
                None => None,
            };
            let top = args
                .and_then(|a| a.get("top"))
                .and_then(|v| v.as_u64())
                .map(|n| n as usize);
            if min_severity.is_some() || top.is_some() {
                report.filtered(&FormatOptions { top, min_severity }).to_json()
            } else {
                report.to_json()
            }
        }
        "roa_profile_suggest" => suggest_release_profile(project_dir)?,
        "roa_baseline" => {
            let cfg = load_config(project_dir)?;
            let bench_cmd = match args.and_then(|a| a.get("bench_cmd")) {
                Some(JsonValue::Null) | None => cfg.bench_cmd.as_deref(),
                Some(v) => v.as_str(),
            };
            let runs = match args.and_then(|a| a.get("runs")) {
                Some(JsonValue::Null) | None => cfg.bench_runs,
                Some(v) => match v.as_f64() {
                    Some(n)
                        if n.is_finite()
                            && n >= 1.0
                            && n.fract() == 0.0
                            && n <= usize::MAX as f64 =>
                    {
                        n as usize
                    }
                    _ => {
                        return Err(
                            "Invalid value for 'runs' (expected integer >= 1)".to_string(),
                        );
                    }
                },
            };
            capture_baseline(project_dir, bench_cmd, runs)?.to_json()
        }
        "roa_gate" => {
            let cfg = load_config(project_dir)?;
            let max_regression_pct = match args.and_then(|a| a.get("max_regression_pct")) {
                Some(JsonValue::Null) | None => cfg.max_regression_pct,
                Some(v) => match v.as_f64() {
                    Some(n) if n.is_finite() && n >= 0.0 => n,
                    _ => {
                        return Err(
                            "Invalid value for 'max_regression_pct' (expected finite number >= 0)"
                                .to_string(),
                        );
                    }
                },
            };
            let run_clippy = match args.and_then(|a| a.get("run_clippy")) {
                Some(JsonValue::Null) | None => cfg.run_clippy_on_gate,
                Some(v) => v.as_bool().ok_or_else(|| {
                    "Invalid value for 'run_clippy' (expected boolean)".to_string()
                })?,
            };
            let auto_rollback = match args.and_then(|a| a.get("auto_rollback")) {
                Some(JsonValue::Null) | None => cfg.auto_rollback,
                Some(v) => v.as_bool().ok_or_else(|| {
                    "Invalid value for 'auto_rollback' (expected boolean)".to_string()
                })?,
            };
            run_gate(project_dir, max_regression_pct, run_clippy, auto_rollback)?.to_json()
        }
        "roa_snapshot" => {
            let label = args
                .and_then(|a| a.get("label"))
                .and_then(|v| v.as_str())
                .unwrap_or("manual");
            create_snapshot(project_dir, label)?.to_json()
        }
        "roa_rollback" => {
            let list_only = args
                .and_then(|a| a.get("list"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if list_only {
                let list = list_snapshots(project_dir)?;
                JsonValue::Array(list.iter().map(|s| s.to_json()).collect())
            } else {
                let id = args.and_then(|a| a.get("id")).and_then(|v| v.as_str());
                rollback_snapshot(project_dir, id)?.to_json()
            }
        }
        "roa_portability" => {
            let report = scan_portability(project_dir)?;
            let top = args
                .and_then(|a| a.get("top"))
                .and_then(|v| v.as_u64())
                .map(|n| n as usize);
            if top.is_some() {
                portability_to_json(&report.filtered(&FormatOptions {
                    top,
                    min_severity: None,
                }))
            } else {
                portability_to_json(&report)
            }
        }
        "roa_doctor" => run_doctor().to_json(),
        other => return Err(format!("Unknown tool: {}", other)),
    };

    Ok(JsonValue::obj(vec![(
        "content",
        JsonValue::Array(vec![JsonValue::obj(vec![
            ("type", JsonValue::String("text".to_string())),
            ("text", JsonValue::String(payload.to_pretty_string())),
        ])]),
    )]))
}

fn tools_list_result() -> JsonValue {
    let tools = vec![
        JsonValue::obj(vec![
            ("name", JsonValue::String("roa_scan".to_string())),
            (
                "description",
                JsonValue::String(
                    "Static analyzer for Rust source code and Cargo.toml release profiles. Detects hot-loop allocations, uncached regex compilation, O(n) collection ops, unbuffered file I/O, and missing release optimizations."
                        .to_string(),
                ),
            ),
            (
                "inputSchema",
                JsonValue::obj(vec![
                    ("type", JsonValue::String("object".to_string())),
                    (
                        "properties",
                        JsonValue::obj(vec![
                            (
                                "path",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("string".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Path to the Rust project directory (defaults to '.').".to_string()),
                                    ),
                                ]),
                            ),
                            (
                                "min_severity",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("string".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Optional minimum severity filter: high, medium, or low.".to_string()),
                                    ),
                                ]),
                            ),
                            (
                                "top",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("integer".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Optional maximum number of findings to return.".to_string()),
                                    ),
                                ]),
                            ),
                        ]),
                    ),
                ]),
            ),
        ]),
        JsonValue::obj(vec![
            ("name", JsonValue::String("roa_profile_suggest".to_string())),
            (
                "description",
                JsonValue::String(
                    "Inspects Cargo.toml and suggests tuned [profile.release] settings (opt-level, lto, codegen-units, strip, panic)."
                        .to_string(),
                ),
            ),
            (
                "inputSchema",
                JsonValue::obj(vec![
                    ("type", JsonValue::String("object".to_string())),
                    (
                        "properties",
                        JsonValue::obj(vec![
                            (
                                "path",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("string".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Path to the Rust project directory (defaults to '.').".to_string()),
                                    ),
                                ]),
                            ),
                            (
                                "min_severity",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("string".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Optional minimum severity filter: high, medium, or low.".to_string()),
                                    ),
                                ]),
                            ),
                            (
                                "top",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("integer".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Optional maximum number of findings to return.".to_string()),
                                    ),
                                ]),
                            ),
                        ]),
                    ),
                ]),
            ),
        ]),
        JsonValue::obj(vec![
            ("name", JsonValue::String("roa_baseline".to_string())),
            (
                "description",
                JsonValue::String(
                    "Captures a baseline snapshot (.roa/baseline.json): runs cargo test, builds --release, records binary sizes, optionally benchmarks bench_cmd, and records scan findings."
                        .to_string(),
                ),
            ),
            (
                "inputSchema",
                JsonValue::obj(vec![
                    ("type", JsonValue::String("object".to_string())),
                    (
                        "properties",
                        JsonValue::obj(vec![
                            (
                                "path",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("string".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Path to the Rust project directory (defaults to '.').".to_string()),
                                    ),
                                ]),
                            ),
                            (
                                "bench_cmd",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("string".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Optional shell command to benchmark (cross-platform: cmd /C on Windows, sh -c on Unix).".to_string()),
                                    ),
                                ]),
                            ),
                            (
                                "runs",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("integer".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Number of timed benchmark runs after 1 warmup run (default 5).".to_string()),
                                    ),
                                ]),
                            ),
                        ]),
                    ),
                ]),
            ),
        ]),
        JsonValue::obj(vec![
            ("name", JsonValue::String("roa_gate".to_string())),
            (
                "description",
                JsonValue::String(
                    "Verifies an optimization against .roa/baseline.json: runs cargo test, optional cargo clippy, cargo build --release, binary size diff, benchmark regression check, and scan delta."
                        .to_string(),
                ),
            ),
            (
                "inputSchema",
                JsonValue::obj(vec![
                    ("type", JsonValue::String("object".to_string())),
                    (
                        "properties",
                        JsonValue::obj(vec![
                            (
                                "path",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("string".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Path to the Rust project directory (defaults to '.').".to_string()),
                                    ),
                                ]),
                            ),
                            (
                                "max_regression_pct",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("number".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Maximum allowed median latency regression percentage (default 5.0).".to_string()),
                                    ),
                                ]),
                            ),
                            (
                                "run_clippy",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("boolean".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Run `cargo clippy --all-targets` as part of the gate (default true).".to_string()),
                                    ),
                                ]),
                            ),
                            (
                                "auto_rollback",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("boolean".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Automatically roll back to the baseline snapshot if the gate fails (default false).".to_string()),
                                    ),
                                ]),
                            ),
                        ]),
                    ),
                ]),
            ),
        ]),
        JsonValue::obj(vec![
            ("name", JsonValue::String("roa_snapshot".to_string())),
            (
                "description",
                JsonValue::String(
                    "Saves a backup snapshot of Cargo.toml, Cargo.lock, and all .rs files under .roa/snapshots/."
                        .to_string(),
                ),
            ),
            (
                "inputSchema",
                JsonValue::obj(vec![
                    ("type", JsonValue::String("object".to_string())),
                    (
                        "properties",
                        JsonValue::obj(vec![
                            (
                                "path",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("string".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Path to the Rust project directory (defaults to '.').".to_string()),
                                    ),
                                ]),
                            ),
                            (
                                "label",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("string".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Optional label for the snapshot (default 'manual').".to_string()),
                                    ),
                                ]),
                            ),
                        ]),
                    ),
                ]),
            ),
        ]),
        JsonValue::obj(vec![
            ("name", JsonValue::String("roa_rollback".to_string())),
            (
                "description",
                JsonValue::String(
                    "Lists available snapshots or restores files from a snapshot under .roa/snapshots/ (creates a pre-rollback safety snapshot first)."
                        .to_string(),
                ),
            ),
            (
                "inputSchema",
                JsonValue::obj(vec![
                    ("type", JsonValue::String("object".to_string())),
                    (
                        "properties",
                        JsonValue::obj(vec![
                            (
                                "path",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("string".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Path to the Rust project directory (defaults to '.').".to_string()),
                                    ),
                                ]),
                            ),
                            (
                                "id",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("string".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Optional snapshot ID to restore (defaults to latest non-safety snapshot).".to_string()),
                                    ),
                                ]),
                            ),
                            (
                                "list",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("boolean".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("If true, lists available snapshots without restoring (default false).".to_string()),
                                    ),
                                ]),
                            ),
                        ]),
                    ),
                ]),
            ),
        ]),
        JsonValue::obj(vec![
            ("name", JsonValue::String("roa_portability".to_string())),
            (
                "description",
                JsonValue::String(
                    "Scans a Rust project for Windows/Linux/macOS portability blockers (unguarded OS APIs, hardcoded shells/paths/env vars, unconditional platform crates, OpenSSL linker risks)."
                        .to_string(),
                ),
            ),
            (
                "inputSchema",
                JsonValue::obj(vec![
                    ("type", JsonValue::String("object".to_string())),
                    (
                        "properties",
                        JsonValue::obj(vec![
                            (
                                "path",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("string".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Path to the Rust project directory (defaults to '.').".to_string()),
                                    ),
                                ]),
                            ),
                            (
                                "top",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::String("integer".to_string())),
                                    (
                                        "description",
                                        JsonValue::String("Optional maximum number of findings to return.".to_string()),
                                    ),
                                ]),
                            ),
                        ]),
                    ),
                ]),
            ),
        ]),
        JsonValue::obj(vec![
            ("name", JsonValue::String("roa_doctor".to_string())),
            (
                "description",
                JsonValue::String(
                    "Checks OS, arch, cargo, rustc, clippy, and git availability so the agent knows which tools are ready."
                        .to_string(),
                ),
            ),
            (
                "inputSchema",
                JsonValue::obj(vec![
                    ("type", JsonValue::String("object".to_string())),
                    ("properties", JsonValue::obj(vec![])),
                ]),
            ),
        ]),
    ];

    JsonValue::obj(vec![("tools", JsonValue::Array(tools))])
}

fn jsonrpc_result(id: JsonValue, result: JsonValue) -> String {
    JsonValue::obj(vec![
        ("jsonrpc", JsonValue::String("2.0".to_string())),
        ("id", id),
        ("result", result),
    ])
    .to_compact_string()
}

fn jsonrpc_error(id: JsonValue, code: i64, message: &str) -> String {
    JsonValue::obj(vec![
        ("jsonrpc", JsonValue::String("2.0".to_string())),
        ("id", id),
        (
            "error",
            JsonValue::obj(vec![
                ("code", JsonValue::Number(code as f64)),
                ("message", JsonValue::String(message.to_string())),
            ]),
        ),
    ])
    .to_compact_string()
}
