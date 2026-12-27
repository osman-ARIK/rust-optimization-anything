use rust_optimization_anything::baseline::{capture_baseline, load_config, run_gate, RoaConfig};
use rust_optimization_anything::json::JsonValue;
use rust_optimization_anything::mcp::handle_message;
use rust_optimization_anything::portability::scan_portability;
use rust_optimization_anything::scanner::{scan_project, Severity};
use rust_optimization_anything::snapshot::{create_snapshot, list_snapshots, rollback_snapshot};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("roa_test_{}_{}_{}", prefix, pid, id));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn scanner_detects_rust_and_cargo_antipatterns() {
    let dir = TempDir::new("scan");
    let src_dir = dir.path().join("src");
    fs::create_dir_all(&src_dir).unwrap();

    fs::write(
        dir.path().join("Cargo.toml"),
        r#"[package]
name = "sample"
version = "0.1.0"
edition = "2021"
"#,
    )
    .unwrap();

    fs::write(
        src_dir.join("main.rs"),
        r#"use std::fs::File;

fn main() {
    let items = vec!["a".to_string(), "b".to_string()];
    for x in &items {
        let _c = x.clone();
        let mut buf = Vec::new();
        buf.push(format!("{}", x));
        println!("{}", buf[0]);
    }
    let _n = items.iter().collect::<Vec<_>>().len();
    let mut v = vec![1, 2, 3];
    let _first = v.remove(0);
    let _ch = "hello".chars().nth(2);
    let _f = File::open("nonexistent.txt");
    let _r = Regex::new("[a-z]+");
}
"#,
    )
    .unwrap();

    let report = scan_project(dir.path()).expect("scan should succeed");
    let ids: Vec<&str> = report.findings.iter().map(|f| f.id).collect();

    assert!(ids.contains(&"CARGO-001"), "expected CARGO-001 in {:?}", ids);
    assert!(ids.contains(&"CARGO-002"), "expected CARGO-002 in {:?}", ids);
    assert!(ids.contains(&"CARGO-003"), "expected CARGO-003 in {:?}", ids);
    assert!(ids.contains(&"ALLOC-001"), "expected ALLOC-001 in {:?}", ids);
    assert!(ids.contains(&"ALLOC-002"), "expected ALLOC-002 in {:?}", ids);
    assert!(ids.contains(&"ALLOC-003"), "expected ALLOC-003 in {:?}", ids);
    assert!(ids.contains(&"ALLOC-004"), "expected ALLOC-004 in {:?}", ids);
    assert!(ids.contains(&"COLL-001"), "expected COLL-001 in {:?}", ids);
    assert!(ids.contains(&"COLL-002"), "expected COLL-002 in {:?}", ids);
    assert!(ids.contains(&"COLL-003"), "expected COLL-003 in {:?}", ids);
    assert!(ids.contains(&"IO-001"), "expected IO-001 in {:?}", ids);
    assert!(ids.contains(&"IO-002"), "expected IO-002 in {:?}", ids);

    // Ensure JSON serialization round-trips cleanly
    let json_text = report.to_json().to_pretty_string();
    let parsed = JsonValue::parse(&json_text).expect("valid JSON");
    assert_eq!(
        parsed
            .get("summary")
            .and_then(|s| s.get("total"))
            .and_then(|v| v.as_u64()),
        Some(report.summary.total as u64)
    );
}

#[test]
fn baseline_and_gate_workflow_succeeds_on_mini_crate() {
    let dir = TempDir::new("gate");
    let src_dir = dir.path().join("src");
    fs::create_dir_all(&src_dir).unwrap();

    fs::write(
        dir.path().join("Cargo.toml"),
        r#"[package]
name = "mini"
version = "0.1.0"
edition = "2021"
"#,
    )
    .unwrap();

    fs::write(
        src_dir.join("main.rs"),
        r#"fn add(a: i32, b: i32) -> i32 {
    a + b
}

fn main() {
    let sum = add(2, 3);
    assert_eq!(sum, 5);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_numbers() {
        assert_eq!(add(1, 2), 3);
    }
}
"#,
    )
    .unwrap();

    let baseline = capture_baseline(dir.path(), None, 1).expect("baseline should succeed");
    assert!(baseline.tests_passed);
    assert!(!baseline.binaries.is_empty(), "expected discovered release binary");
    assert!(baseline.scan_total >= 1, "expected missing release profile findings");

    // Apply optimization to Cargo.toml
    fs::write(
        dir.path().join("Cargo.toml"),
        r#"[package]
name = "mini"
version = "0.1.0"
edition = "2021"

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
strip = true
panic = "abort"
"#,
    )
    .unwrap();

    let gate = run_gate(dir.path(), 5.0, false, false).expect("gate should succeed");
    assert!(gate.passed, "expected gate pass, reasons: {:?}", gate.reasons);
    assert!(gate.tests_passed);
    assert!(gate.scan_delta < 0, "expected fewer findings after tuning profile");
}

#[test]
fn mcp_handles_initialize_list_and_tool_calls() {
    let dir = TempDir::new("mcp");
    fs::write(
        dir.path().join("Cargo.toml"),
        r#"[package]
name = "mcpdemo"
version = "0.1.0"
edition = "2021"
"#,
    )
    .unwrap();

    let init_resp = handle_message(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#)
        .expect("initialize reply");
    let init_json = JsonValue::parse(&init_resp).unwrap();
    assert_eq!(
        init_json
            .get("result")
            .and_then(|r| r.get("serverInfo"))
            .and_then(|s| s.get("name"))
            .and_then(|n| n.as_str()),
        Some("rust-optimization-anything")
    );

    assert!(
        handle_message(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none()
    );

    let list_resp = handle_message(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
        .expect("tools/list reply");
    let list_json = JsonValue::parse(&list_resp).unwrap();
    let tools = list_json
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(|t| t.as_array())
        .unwrap();
    assert_eq!(tools.len(), 8);

    let escaped_path = dir.path().to_string_lossy().replace('\\', "\\\\");
    let call_req = format!(
        r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"roa_profile_suggest","arguments":{{"path":"{}"}}}}}}"#,
        escaped_path
    );
    let call_resp = handle_message(&call_req).expect("tools/call reply");
    let call_json = JsonValue::parse(&call_resp).unwrap();
    let text = call_json
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .and_then(|item| item.get("text"))
        .and_then(|t| t.as_str())
        .expect("text content");
    assert!(text.contains("[profile.release]"));
    assert!(text.contains("lto"));

    let snap_req = format!(
        r#"{{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{{"name":"roa_snapshot","arguments":{{"path":"{}","label":"mcp-test"}}}}}}"#,
        escaped_path
    );
    let snap_resp = handle_message(&snap_req).expect("roa_snapshot reply");
    let snap_json = JsonValue::parse(&snap_resp).unwrap();
    let snap_text = snap_json
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .and_then(|item| item.get("text"))
        .and_then(|t| t.as_str())
        .expect("snapshot text content");
    assert!(snap_text.contains("mcp-test"));

    let doc_req = r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"roa_doctor","arguments":{}}}"#;
    let doc_resp = handle_message(doc_req).expect("roa_doctor reply");
    let doc_json = JsonValue::parse(&doc_resp).unwrap();
    let doc_text = doc_json
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .and_then(|item| item.get("text"))
        .and_then(|t| t.as_str())
        .expect("doctor text content");
    assert!(doc_text.contains("roa_version"));
    assert!(doc_text.contains("zero_compiler_features"));

    let port_req = format!(
        r#"{{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{{"name":"roa_portability","arguments":{{"path":"{}"}}}}}}"#,
        escaped_path
    );
    let port_resp = handle_message(&port_req).expect("roa_portability reply");
    let port_json = JsonValue::parse(&port_resp).unwrap();
    let port_text = port_json
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .and_then(|item| item.get("text"))
        .and_then(|t| t.as_str())
        .expect("portability text content");
    assert!(port_text.contains("findings"));
}

#[test]
fn portability_detects_os_blockers_and_respects_cfg_guards() {
    let dir = TempDir::new("port");
    let src_dir = dir.path().join("src");
    fs::create_dir_all(&src_dir).unwrap();

    fs::write(
        dir.path().join("Cargo.toml"),
        r#"[package]
name = "portdemo"
version = "0.1.0"
edition = "2021"

[dependencies]
winapi = "0.3"
openssl = "0.10"
"#,
    )
    .unwrap();

    fs::write(
        src_dir.join("main.rs"),
        r#"use std::process::Command;
use std::env;

#[cfg(unix)]
fn unix_ok() {
    let _p = std::os::unix::fs::PermissionsExt::from_mode;
}

fn unguarded() {
    let _ = std::os::windows::fs::MetadataExt::file_size;
    let _ = std::os::unix::process::CommandExt::exec;
    let _ = Command::new("sh").arg("-c").arg("echo hi");
    let _tmp = "/tmp/roa_demo.txt";
    let _home = env::var("HOME");
}

fn main() {}
"#,
    )
    .unwrap();

    let report = scan_portability(dir.path()).expect("portability scan");
    let ids: Vec<&str> = report.findings.iter().map(|f| f.id).collect();
    assert!(ids.contains(&"PORT-001"), "expected PORT-001 in {:?}", ids);
    assert!(ids.contains(&"PORT-002"), "expected PORT-002 in {:?}", ids);
    assert!(ids.contains(&"PORT-003"), "expected PORT-003 in {:?}", ids);
    assert!(ids.contains(&"PORT-004"), "expected PORT-004 in {:?}", ids);
    assert!(ids.contains(&"PORT-005"), "expected PORT-005 in {:?}", ids);
    assert!(ids.contains(&"PORT-006"), "expected PORT-006 in {:?}", ids);
    assert!(ids.contains(&"PORT-007"), "expected PORT-007 in {:?}", ids);

    // The guarded #[cfg(unix)] function must not be flagged
    assert!(
        !report
            .findings
            .iter()
            .any(|f| f.snippet.contains("PermissionsExt")),
        "guarded unix API should not be flagged"
    );
}

#[test]
fn portability_ignores_block_comments_and_scans_toml_subtables_and_workspace_deps() {
    let dir = TempDir::new("port_comments_toml");
    let src_dir = dir.path().join("src");
    fs::create_dir_all(&src_dir).unwrap();

    fs::write(
        dir.path().join("Cargo.toml"),
        r#"[workspace]
members = []

[workspace.dependencies]
nix = "0.29"
openssl.version = "0.10"
openssl.features = ["vendored"]

[dependencies.openssl-sys]
version = "0.9"

[workspace.dependencies.winapi]
version = "0.3"

[target.'cfg(unix)'.dependencies]
termios = "0.3"

[target.'cfg(unix)'.dependencies.jemallocator]
version = "0.5"
"#,
    )
    .unwrap();

    fs::write(
        src_dir.join("main.rs"),
        r#"fn commented_out() {
    /* std::os::unix::fs::PermissionsExt */
    /*
       std::os::windows::fs::MetadataExt
       Command::new("sh")
       /* nested block comment: "/tmp/ignored" */
       std::os::unix::process::CommandExt
    */
    let _quote = '"';
    let _glob = "/tmp/*not_a_comment*/file";
}

fn main() {}
"#,
    )
    .unwrap();

    let report = scan_portability(dir.path()).expect("portability scan");

    // Block-commented OS APIs and shells must not be flagged
    assert!(
        !report.findings.iter().any(|f| f.id == "PORT-001"),
        "block-commented Unix API should not trigger PORT-001: {:?}",
        report.findings
    );
    assert!(
        !report.findings.iter().any(|f| f.id == "PORT-002"),
        "block-commented Windows API should not trigger PORT-002: {:?}",
        report.findings
    );
    assert!(
        !report.findings.iter().any(|f| f.id == "PORT-003"),
        "block-commented shell should not trigger PORT-003: {:?}",
        report.findings
    );

    // Real hardcoded path string containing /* ... */ must still be flagged
    assert!(
        report.findings.iter().any(|f| f.id == "PORT-004" && f.line == 10),
        "expected PORT-004 on line 10 for /tmp/*not_a_comment*/file: {:?}",
        report.findings
    );

    // Workspace and subtable unconditional dependencies must be flagged with accurate lines
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.id == "PORT-006" && f.message.contains("`nix`") && f.line == 5),
        "expected PORT-006 for workspace.dependencies nix on line 5: {:?}",
        report.findings
    );
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.id == "PORT-007" && f.message.contains("`openssl`") && f.line == 6),
        "expected PORT-007 for dotted openssl on line 6: {:?}",
        report.findings
    );
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.id == "PORT-007" && f.message.contains("`openssl-sys`") && f.line == 9),
        "expected PORT-007 for [dependencies.openssl-sys] on line 9: {:?}",
        report.findings
    );
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.id == "PORT-006" && f.message.contains("`winapi`") && f.line == 12),
        "expected PORT-006 for [workspace.dependencies.winapi] on line 12: {:?}",
        report.findings
    );

    // Conditional target dependencies must NOT be flagged
    assert!(
        !report
            .findings
            .iter()
            .any(|f| f.message.contains("termios") || f.message.contains("jemallocator")),
        "cfg-guarded target dependencies should not be flagged: {:?}",
        report.findings
    );
}

#[test]
fn snapshot_and_rollback_restores_modified_files() {
    let dir = TempDir::new("rollback");
    let src_dir = dir.path().join("src");
    fs::create_dir_all(&src_dir).unwrap();

    let orig_toml = "[package]\nname = \"rb\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";
    let orig_main = "fn main() { println!(\"original\"); }\n";
    fs::write(dir.path().join("Cargo.toml"), orig_toml).unwrap();
    fs::write(src_dir.join("main.rs"), orig_main).unwrap();

    let info = create_snapshot(dir.path(), "clean").expect("create snapshot");
    assert_eq!(info.file_count, 2);

    // Mutate both files
    fs::write(dir.path().join("Cargo.toml"), "# broken\n").unwrap();
    fs::write(src_dir.join("main.rs"), "fn main() { panic!(\"oops\"); }\n").unwrap();

    let rb = rollback_snapshot(dir.path(), Some(&info.id)).expect("rollback");
    assert_eq!(rb.snapshot_id, info.id);
    assert_eq!(rb.restored_files.len(), 2);
    assert!(rb.safety_snapshot_id.is_some());

    assert_eq!(fs::read_to_string(dir.path().join("Cargo.toml")).unwrap(), orig_toml);
    assert_eq!(fs::read_to_string(src_dir.join("main.rs")).unwrap(), orig_main);

    let list = list_snapshots(dir.path()).expect("list snapshots");
    assert!(list.len() >= 2, "expected original and pre-rollback safety snapshot");
}

#[test]
fn scanner_smart_clone_new_rules_and_markdown() {
    let dir = TempDir::new("smart_scan");
    let src_dir = dir.path().join("src");
    fs::create_dir_all(&src_dir).unwrap();

    fs::write(
        dir.path().join("Cargo.toml"),
        r#"[package]
name = "smart"
version = "0.1.0"
edition = "2021"

[profile.release]
debug = true
"#,
    )
    .unwrap();

    fs::write(
        src_dir.join("main.rs"),
        r#"fn work(items: &[&str], tx: &String, shared: &String, m: &std::sync::Mutex<usize>) {
    for item in items {
        let _arc = Arc::clone(shared);
        let _cheap = tx.clone();
        let _owned = item.to_string();
        let _guard = m.lock();
    }
}
fn main() {}
"#,
    )
    .unwrap();

    let report = scan_project(dir.path()).expect("scan should succeed");
    let ids: Vec<&str> = report.findings.iter().map(|f| f.id).collect();
    assert!(ids.contains(&"CARGO-005"), "expected CARGO-005 in {:?}", ids);
    assert!(ids.contains(&"STR-001"), "expected STR-001 in {:?}", ids);
    assert!(ids.contains(&"LOCK-001"), "expected LOCK-001 in {:?}", ids);

    // Explicit Arc::clone should be skipped completely
    assert!(
        !report.findings.iter().any(|f| f.snippet.contains("Arc::clone")),
        "Arc::clone should not be flagged"
    );

    // tx.clone() should be downgraded to Low
    let tx_finding = report
        .findings
        .iter()
        .find(|f| f.snippet.contains("tx.clone()"))
        .expect("tx.clone() finding should exist");
    assert_eq!(tx_finding.severity, Severity::Low);

    let md = report.format_markdown();
    assert!(md.contains("# rust-optimization-anything"));
    assert!(md.contains("## Top Hotspot Files"));
    assert!(md.contains("LOCK-001"));
}

#[test]
fn config_json_drives_cli_and_mcp_defaults_with_flag_overrides() {
    let dir = TempDir::new("config_e2e");
    let src_dir = dir.path().join("src");
    fs::create_dir_all(&src_dir).unwrap();

    fs::write(
        dir.path().join("Cargo.toml"),
        r#"[package]
name = "cfgdemo"
version = "0.1.0"
edition = "2021"

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
strip = true
panic = "abort"
"#,
    )
    .unwrap();

    fs::write(
        src_dir.join("main.rs"),
        r#"fn main() {
    assert_eq!(1 + 1, 2);
}

#[cfg(test)]
mod tests {
    #[test]
    fn ok() {
        assert_eq!(2 + 2, 4);
    }
}
"#,
    )
    .unwrap();

    let roa_bin = env!("CARGO_BIN_EXE_roa");

    // 1. `roa init` creates default config readable by `load_config`
    let init_out = std::process::Command::new(roa_bin)
        .args(["init", dir.path().to_str().unwrap()])
        .output()
        .expect("run roa init");
    assert!(
        init_out.status.success(),
        "roa init failed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );
    assert_eq!(load_config(dir.path()).expect("default cfg"), RoaConfig::default());

    // 2. Customize .roa/config.json
    fs::write(
        dir.path().join(".roa").join("config.json"),
        r#"{
  "max_regression_pct": 12.5,
  "bench_runs": 2,
  "run_clippy_on_gate": false,
  "bench_cmd": "echo ok"
}"#,
    )
    .unwrap();
    let cfg = load_config(dir.path()).expect("custom cfg");
    assert_eq!(cfg.max_regression_pct, 12.5);
    assert_eq!(cfg.bench_runs, 2);
    assert!(!cfg.run_clippy_on_gate);
    assert_eq!(cfg.bench_cmd.as_deref(), Some("echo ok"));

    // 3. MCP roa_baseline and roa_gate pick up config defaults when args omitted
    let escaped_path = dir.path().to_string_lossy().replace('\\', "\\\\");
    let mcp_base_req = format!(
        r#"{{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{{"name":"roa_baseline","arguments":{{"path":"{}"}}}}}}"#,
        escaped_path
    );
    let mcp_base_resp = handle_message(&mcp_base_req).expect("roa_baseline reply");
    let mcp_base_json = JsonValue::parse(&mcp_base_resp).expect("valid mcp json");
    let mcp_base_text = mcp_base_json
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .and_then(|item| item.get("text"))
        .and_then(|t| t.as_str())
        .expect("baseline text");
    let mcp_base_payload = JsonValue::parse(mcp_base_text).expect("valid baseline payload");
    assert_eq!(
        mcp_base_payload.get("bench_cmd").and_then(|v| v.as_str()),
        Some("echo ok")
    );
    assert_eq!(
        mcp_base_payload
            .get("bench_stats")
            .and_then(|s| s.get("runs"))
            .and_then(|v| v.as_u64()),
        Some(2)
    );

    let mcp_gate_req = format!(
        r#"{{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{{"name":"roa_gate","arguments":{{"path":"{}"}}}}}}"#,
        escaped_path
    );
    let mcp_gate_resp = handle_message(&mcp_gate_req).expect("roa_gate reply");
    let mcp_gate_json = JsonValue::parse(&mcp_gate_resp).expect("valid mcp gate json");
    let mcp_gate_text = mcp_gate_json
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .and_then(|item| item.get("text"))
        .and_then(|t| t.as_str())
        .expect("gate text");
    let mcp_gate_payload = JsonValue::parse(mcp_gate_text).expect("valid gate payload");
    assert!(
        matches!(mcp_gate_payload.get("clippy_passed"), Some(JsonValue::Null)),
        "expected clippy skipped via config, got {:?}",
        mcp_gate_payload.get("clippy_passed")
    );

    // 4. CLI baseline uses config bench_cmd and respects --runs override even before positional path
    let cli_base = std::process::Command::new(roa_bin)
        .args([
            "baseline",
            "--format",
            "json",
            "--runs",
            "3",
            dir.path().to_str().unwrap(),
        ])
        .output()
        .expect("run roa baseline");
    assert!(
        cli_base.status.success(),
        "roa baseline failed: {}",
        String::from_utf8_lossy(&cli_base.stderr)
    );
    let cli_base_json =
        JsonValue::parse(&String::from_utf8_lossy(&cli_base.stdout)).expect("valid cli base json");
    assert_eq!(
        cli_base_json.get("bench_cmd").and_then(|v| v.as_str()),
        Some("echo ok")
    );
    assert_eq!(
        cli_base_json
            .get("bench_stats")
            .and_then(|s| s.get("runs"))
            .and_then(|v| v.as_u64()),
        Some(3)
    );

    // 5. CLI gate uses run_clippy_on_gate=false from config
    let cli_gate = std::process::Command::new(roa_bin)
        .args(["gate", "--format", "json", dir.path().to_str().unwrap()])
        .output()
        .expect("run roa gate");
    let cli_gate_json =
        JsonValue::parse(&String::from_utf8_lossy(&cli_gate.stdout)).expect("valid cli gate json");
    assert!(matches!(
        cli_gate_json.get("clippy_passed"),
        Some(JsonValue::Null)
    ));

    // 6. Invalid config fails cleanly in both MCP and CLI
    fs::write(dir.path().join(".roa").join("config.json"), "{broken json").unwrap();
    let bad_mcp_resp = handle_message(&mcp_gate_req).expect("bad mcp reply");
    let bad_mcp_json = JsonValue::parse(&bad_mcp_resp).expect("valid bad mcp json");
    assert_eq!(
        bad_mcp_json
            .get("result")
            .and_then(|r| r.get("isError"))
            .and_then(|v| v.as_bool()),
        Some(true)
    );

    let bad_cli = std::process::Command::new(roa_bin)
        .args(["gate", dir.path().to_str().unwrap()])
        .output()
        .expect("run bad roa gate");
    assert!(!bad_cli.status.success());
    assert!(String::from_utf8_lossy(&bad_cli.stderr).contains("Invalid JSON in config"));
}
