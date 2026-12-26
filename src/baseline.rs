use crate::i18n::{t, Lang};
use crate::json::JsonValue;
use crate::runner::{
    discover_release_binaries, round2, run_cargo_clippy, run_cargo_release_build, run_cargo_test,
    run_shell_benchmark, BenchStats, BinaryArtifact,
};
use crate::scanner::scan_project;
use crate::snapshot::{create_snapshot, rollback_snapshot};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const ROA_DIR: &str = ".roa";
const BASELINE_FILE: &str = "baseline.json";
const CONFIG_FILE: &str = "config.json";

#[derive(Debug, Clone)]
pub struct Baseline {
    pub timestamp_unix: u64,
    pub os: String,
    pub arch: String,
    pub tests_passed: bool,
    pub release_build_ms: f64,
    pub binaries: Vec<BinaryArtifact>,
    pub bench_cmd: Option<String>,
    pub bench_stats: Option<BenchStats>,
    pub scan_total: usize,
    pub scan_high: usize,
    pub snapshot_id: Option<String>,
}

impl Baseline {
    pub fn to_json(&self) -> JsonValue {
        let bench_cmd_val = match &self.bench_cmd {
            Some(c) => JsonValue::String(c.clone()),
            None => JsonValue::Null,
        };
        let bench_stats_val = match &self.bench_stats {
            Some(s) => s.to_json(),
            None => JsonValue::Null,
        };
        JsonValue::obj(vec![
            (
                "timestamp_unix",
                JsonValue::Number(self.timestamp_unix as f64),
            ),
            ("os", JsonValue::String(self.os.clone())),
            ("arch", JsonValue::String(self.arch.clone())),
            ("tests_passed", JsonValue::Bool(self.tests_passed)),
            (
                "release_build_ms",
                JsonValue::Number(round2(self.release_build_ms)),
            ),
            (
                "binaries",
                JsonValue::Array(self.binaries.iter().map(|b| b.to_json()).collect()),
            ),
            ("bench_cmd", bench_cmd_val),
            ("bench_stats", bench_stats_val),
            ("scan_total", JsonValue::Number(self.scan_total as f64)),
            ("scan_high", JsonValue::Number(self.scan_high as f64)),
            (
                "snapshot_id",
                match &self.snapshot_id {
                    Some(s) => JsonValue::String(s.clone()),
                    None => JsonValue::Null,
                },
            ),
        ])
    }

    pub fn from_json(val: &JsonValue) -> Result<Self, String> {
        let binaries = val
            .get("binaries")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(BinaryArtifact::from_json)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let bench_cmd = val
            .get("bench_cmd")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        let bench_stats = val.get("bench_stats").and_then(BenchStats::from_json);

        Ok(Self {
            timestamp_unix: val
                .get("timestamp_unix")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            os: val
                .get("os")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string(),
            arch: val
                .get("arch")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string(),
            tests_passed: val
                .get("tests_passed")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            release_build_ms: val
                .get("release_build_ms")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0),
            binaries,
            bench_cmd,
            bench_stats,
            scan_total: val.get("scan_total").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
            scan_high: val.get("scan_high").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
            snapshot_id: val
                .get("snapshot_id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
        })
    }

    pub fn format_human(&self) -> String {
        self.format_human_lang(Lang::En)
    }

    pub fn format_human_lang(&self, lang: Lang) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "roa baseline {} ({}-{})\n",
            t(lang, "saved", "kaydedildi"),
            self.os,
            self.arch
        ));
        out.push_str(&format!(
            "  tests:         {}\n",
            if self.tests_passed {
                t(lang, "PASS", "GECTI")
            } else {
                t(lang, "FAIL", "KALDI")
            }
        ));
        out.push_str(&format!(
            "  {}: {:.2} ms\n",
            t(lang, "release build", "release derleme"),
            self.release_build_ms
        ));
        if self.binaries.is_empty() {
            out.push_str(&format!(
                "  binaries:      {}\n",
                t(lang, "(none / library crate)", "(yok / kutuphane projesi)")
            ));
        } else {
            for b in &self.binaries {
                out.push_str(&format!(
                    "  binary:        {} ({} bytes)\n",
                    b.name, b.size_bytes
                ));
            }
        }
        if let Some(ref stats) = self.bench_stats {
            out.push_str(&format!(
                "  bench median:  {:.2} ms (min {:.2} / p95 {:.2} / max {:.2}, {} runs)\n",
                stats.median_ms, stats.min_ms, stats.p95_ms, stats.max_ms, stats.runs
            ));
        }
        out.push_str(&format!(
            "  {}: {} ({} {})\n",
            t(lang, "scan findings", "tarama bulgulari"),
            self.scan_total,
            self.scan_high,
            t(lang, "high", "yuksek")
        ));
        if let Some(ref snap) = self.snapshot_id {
            out.push_str(&format!(
                "  snapshot:      {} ({}: `roa rollback --id {}`)\n",
                snap,
                t(lang, "restore with", "geri almak icin"),
                snap
            ));
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct BinaryDelta {
    pub name: String,
    pub before_bytes: u64,
    pub after_bytes: u64,
    pub delta_bytes: i64,
}

impl BinaryDelta {
    pub fn to_json(&self) -> JsonValue {
        JsonValue::obj(vec![
            ("name", JsonValue::String(self.name.clone())),
            ("before_bytes", JsonValue::Number(self.before_bytes as f64)),
            ("after_bytes", JsonValue::Number(self.after_bytes as f64)),
            ("delta_bytes", JsonValue::Number(self.delta_bytes as f64)),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct GateReport {
    pub passed: bool,
    pub reasons: Vec<String>,
    pub tests_passed: bool,
    pub clippy_passed: Option<bool>,
    pub build_ms_delta: f64,
    pub binary_size_deltas: Vec<BinaryDelta>,
    pub speedup_pct: Option<f64>,
    pub latency_delta_pct: Option<f64>,
    pub scan_delta: i64,
    pub scan_total_after: usize,
    pub rolled_back: bool,
    pub rollback_snapshot_id: Option<String>,
}

impl GateReport {
    pub fn to_json(&self) -> JsonValue {
        let clippy_val = match self.clippy_passed {
            Some(b) => JsonValue::Bool(b),
            None => JsonValue::Null,
        };
        let speedup_val = match self.speedup_pct {
            Some(v) => JsonValue::Number(round2(v)),
            None => JsonValue::Null,
        };
        let latency_val = match self.latency_delta_pct {
            Some(v) => JsonValue::Number(round2(v)),
            None => JsonValue::Null,
        };
        JsonValue::obj(vec![
            ("passed", JsonValue::Bool(self.passed)),
            (
                "reasons",
                JsonValue::Array(
                    self.reasons
                        .iter()
                        .map(|r| JsonValue::String(r.clone()))
                        .collect(),
                ),
            ),
            ("tests_passed", JsonValue::Bool(self.tests_passed)),
            ("clippy_passed", clippy_val),
            (
                "build_ms_delta",
                JsonValue::Number(round2(self.build_ms_delta)),
            ),
            (
                "binary_size_deltas",
                JsonValue::Array(
                    self.binary_size_deltas
                        .iter()
                        .map(|d| d.to_json())
                        .collect(),
                ),
            ),
            ("speedup_pct", speedup_val),
            ("latency_delta_pct", latency_val),
            ("scan_delta", JsonValue::Number(self.scan_delta as f64)),
            (
                "scan_total_after",
                JsonValue::Number(self.scan_total_after as f64),
            ),
            ("rolled_back", JsonValue::Bool(self.rolled_back)),
            (
                "rollback_snapshot_id",
                match &self.rollback_snapshot_id {
                    Some(s) => JsonValue::String(s.clone()),
                    None => JsonValue::Null,
                },
            ),
        ])
    }

    pub fn format_human(&self) -> String {
        self.format_human_lang(Lang::En)
    }

    pub fn format_human_lang(&self, lang: Lang) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "roa gate: {}\n",
            if self.passed {
                t(lang, "PASSED", "GECTI")
            } else {
                t(lang, "FAILED", "BASARISIZ")
            }
        ));
        out.push_str(&format!(
            "  tests:          {}\n",
            if self.tests_passed {
                t(lang, "PASS", "GECTI")
            } else {
                t(lang, "FAIL", "KALDI")
            }
        ));
        if let Some(c) = self.clippy_passed {
            out.push_str(&format!(
                "  clippy:         {}\n",
                if c {
                    t(lang, "PASS", "GECTI")
                } else {
                    t(lang, "FAIL", "KALDI")
                }
            ));
        }
        out.push_str(&format!(
            "  {}:     {:+.2} ms\n",
            t(lang, "build time", "derleme suresi"),
            self.build_ms_delta
        ));
        for d in &self.binary_size_deltas {
            out.push_str(&format!(
                "  binary {}:  {} -> {} bytes ({:+})\n",
                d.name, d.before_bytes, d.after_bytes, d.delta_bytes
            ));
        }
        if let (Some(speedup), Some(lat_delta)) = (self.speedup_pct, self.latency_delta_pct) {
            out.push_str(&format!(
                "  bench delta:    {:+.2}% latency ({:+.2}% speedup)\n",
                lat_delta, speedup
            ));
        }
        out.push_str(&format!(
            "  {}:  {} ({:+})\n",
            t(lang, "scan findings", "tarama bulgulari"),
            self.scan_total_after,
            self.scan_delta
        ));
        if self.rolled_back {
            out.push_str(&format!(
                "  rollback:       {} {}\n",
                t(lang, "AUTO-ROLLED BACK to", "OTOMATIK GERI ALINDI ->"),
                self.rollback_snapshot_id
                    .as_deref()
                    .unwrap_or("latest snapshot")
            ));
        }
        if !self.reasons.is_empty() {
            out.push_str(&format!("  {}:\n", t(lang, "reasons", "nedenler")));
            for r in &self.reasons {
                out.push_str(&format!("    - {}\n", r));
            }
        }
        out
    }
}

pub fn baseline_path(project_dir: &Path) -> PathBuf {
    project_dir.join(ROA_DIR).join(BASELINE_FILE)
}

pub fn config_path(project_dir: &Path) -> PathBuf {
    project_dir.join(ROA_DIR).join(CONFIG_FILE)
}

pub fn init_project(project_dir: &Path) -> Result<PathBuf, String> {
    let dir = project_dir.join(ROA_DIR);
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create {}: {}", dir.display(), e))?;
    let cfg = config_path(project_dir);
    if !cfg.exists() {
        let default_cfg = JsonValue::obj(vec![
            ("max_regression_pct", JsonValue::Number(5.0)),
            ("bench_runs", JsonValue::Number(5.0)),
            ("run_clippy_on_gate", JsonValue::Bool(true)),
        ]);
        fs::write(&cfg, default_cfg.to_pretty_string())
            .map_err(|e| format!("Failed to write {}: {}", cfg.display(), e))?;
    }
    Ok(cfg)
}

pub fn capture_baseline(
    project_dir: &Path,
    bench_cmd: Option<&str>,
    runs: usize,
) -> Result<Baseline, String> {
    if !project_dir.join("Cargo.toml").exists() {
        return Err(format!("Cargo.toml not found in {}", project_dir.display()));
    }

    let test_out = run_cargo_test(project_dir);
    if !test_out.passed {
        return Err(format!(
            "Baseline aborted: `cargo test` failed:\n{}",
            test_out.stderr_tail
        ));
    }

    let build_out = run_cargo_release_build(project_dir);
    if !build_out.passed {
        return Err(format!(
            "Baseline aborted: `cargo build --release` failed:\n{}",
            build_out.stderr_tail
        ));
    }

    let binaries = discover_release_binaries(project_dir);

    let bench_stats = if let Some(cmd) = bench_cmd {
        Some(run_shell_benchmark(project_dir, cmd, runs)?)
    } else {
        None
    };

    let scan = scan_project(project_dir)?;
    let snapshot_id = Some(create_snapshot(project_dir, "baseline")?.id);

    let baseline = Baseline {
        timestamp_unix: current_unix_timestamp(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        tests_passed: test_out.passed,
        release_build_ms: build_out.duration_ms,
        binaries,
        bench_cmd: bench_cmd.map(|s| s.to_string()),
        bench_stats,
        scan_total: scan.summary.total,
        scan_high: scan.summary.high,
        snapshot_id,
    };

    let roa_dir = project_dir.join(ROA_DIR);
    fs::create_dir_all(&roa_dir)
        .map_err(|e| format!("Failed to create {}: {}", roa_dir.display(), e))?;
    let path = baseline_path(project_dir);
    fs::write(&path, baseline.to_json().to_pretty_string())
        .map_err(|e| format!("Failed to save {}: {}", path.display(), e))?;

    Ok(baseline)
}

pub fn load_baseline(project_dir: &Path) -> Result<Baseline, String> {
    let path = baseline_path(project_dir);
    let content = fs::read_to_string(&path).map_err(|_| {
        format!(
            "No baseline found at {}. Run `roa baseline` first.",
            path.display()
        )
    })?;
    let json = JsonValue::parse(&content)
        .map_err(|e| format!("Corrupt baseline JSON at {}: {}", path.display(), e))?;
    Baseline::from_json(&json)
}

pub fn run_gate(
    project_dir: &Path,
    max_regression_pct: f64,
    run_clippy: bool,
    auto_rollback: bool,
) -> Result<GateReport, String> {
    let base = load_baseline(project_dir)?;
    let mut reasons = Vec::new();

    let test_out = run_cargo_test(project_dir);
    if !test_out.passed {
        reasons.push(format!("`cargo test` failed:\n{}", test_out.stderr_tail));
    }

    let clippy_passed = if run_clippy {
        let clippy_out = run_cargo_clippy(project_dir);
        if !clippy_out.passed {
            reasons.push(format!(
                "`cargo clippy --all-targets` failed:\n{}",
                clippy_out.stderr_tail
            ));
        }
        Some(clippy_out.passed)
    } else {
        None
    };

    let build_out = run_cargo_release_build(project_dir);
    if !build_out.passed {
        reasons.push(format!(
            "`cargo build --release` failed:\n{}",
            build_out.stderr_tail
        ));
    }
    let build_ms_delta = build_out.duration_ms - base.release_build_ms;

    let after_bins = discover_release_binaries(project_dir);
    let mut binary_size_deltas = Vec::new();
    for before in &base.binaries {
        if let Some(after) = after_bins.iter().find(|b| b.name == before.name) {
            binary_size_deltas.push(BinaryDelta {
                name: before.name.clone(),
                before_bytes: before.size_bytes,
                after_bytes: after.size_bytes,
                delta_bytes: after.size_bytes as i64 - before.size_bytes as i64,
            });
        }
    }

    let mut speedup_pct = None;
    let mut latency_delta_pct = None;
    if let (Some(ref cmd), Some(ref base_stats)) = (&base.bench_cmd, &base.bench_stats) {
        match run_shell_benchmark(project_dir, cmd, base_stats.runs) {
            Ok(after_stats) => {
                if base_stats.median_ms > 0.0 {
                    let delta = ((after_stats.median_ms - base_stats.median_ms)
                        / base_stats.median_ms)
                        * 100.0;
                    latency_delta_pct = Some(delta);
                    speedup_pct = Some(-delta);
                    if delta > max_regression_pct {
                        reasons.push(format!(
                            "Benchmark median latency regressed by {:.2}% (limit: {:.2}%)",
                            delta, max_regression_pct
                        ));
                    }
                }
            }
            Err(e) => {
                reasons.push(format!("Benchmark failed: {}", e));
            }
        }
    }

    let scan = scan_project(project_dir)?;
    let scan_delta = scan.summary.total as i64 - base.scan_total as i64;

    let passed = reasons.is_empty();
    let mut rolled_back = false;
    let mut rollback_snapshot_id = None;

    if !passed && auto_rollback {
        match rollback_snapshot(project_dir, base.snapshot_id.as_deref()) {
            Ok(rb) => {
                rolled_back = true;
                rollback_snapshot_id = Some(rb.snapshot_id);
            }
            Err(e) => {
                reasons.push(format!("Auto-rollback failed: {}", e));
            }
        }
    }

    Ok(GateReport {
        passed,
        reasons,
        tests_passed: test_out.passed,
        clippy_passed,
        build_ms_delta,
        binary_size_deltas,
        speedup_pct,
        latency_delta_pct,
        scan_delta,
        scan_total_after: scan.summary.total,
        rolled_back,
        rollback_snapshot_id,
    })
}

fn current_unix_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
