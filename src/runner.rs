use crate::i18n::{t, Lang};
use crate::json::JsonValue;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct BinaryArtifact {
    pub name: String,
    pub size_bytes: u64,
}

impl BinaryArtifact {
    pub fn to_json(&self) -> JsonValue {
        JsonValue::obj(vec![
            ("name", JsonValue::String(self.name.clone())),
            ("size_bytes", JsonValue::Number(self.size_bytes as f64)),
        ])
    }

    pub fn from_json(val: &JsonValue) -> Option<Self> {
        let name = val.get("name")?.as_str()?.to_string();
        let size_bytes = val.get("size_bytes")?.as_u64()?;
        Some(Self { name, size_bytes })
    }
}

#[derive(Debug, Clone)]
pub struct BenchStats {
    pub runs: usize,
    pub min_ms: f64,
    pub median_ms: f64,
    pub mean_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
}

impl BenchStats {
    pub fn to_json(&self) -> JsonValue {
        JsonValue::obj(vec![
            ("runs", JsonValue::Number(self.runs as f64)),
            ("min_ms", JsonValue::Number(round2(self.min_ms))),
            ("median_ms", JsonValue::Number(round2(self.median_ms))),
            ("mean_ms", JsonValue::Number(round2(self.mean_ms))),
            ("p95_ms", JsonValue::Number(round2(self.p95_ms))),
            ("max_ms", JsonValue::Number(round2(self.max_ms))),
        ])
    }

    pub fn from_json(val: &JsonValue) -> Option<Self> {
        Some(Self {
            runs: val.get("runs")?.as_u64()? as usize,
            min_ms: val.get("min_ms")?.as_f64()?,
            median_ms: val.get("median_ms")?.as_f64()?,
            mean_ms: val.get("mean_ms")?.as_f64()?,
            p95_ms: val.get("p95_ms")?.as_f64()?,
            max_ms: val.get("max_ms")?.as_f64()?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct CommandOutcome {
    pub passed: bool,
    pub duration_ms: f64,
    pub stderr_tail: String,
}

pub fn run_cargo_test(project_dir: &Path) -> CommandOutcome {
    run_cargo_subcommand(project_dir, &["test"])
}

pub fn run_cargo_release_build(project_dir: &Path) -> CommandOutcome {
    run_cargo_subcommand(project_dir, &["build", "--release"])
}

pub fn run_cargo_clippy(project_dir: &Path) -> CommandOutcome {
    run_cargo_subcommand(project_dir, &["clippy", "--all-targets"])
}

fn run_cargo_subcommand(project_dir: &Path, args: &[&str]) -> CommandOutcome {
    let start = Instant::now();
    let result = Command::new("cargo")
        .args(args)
        .current_dir(project_dir)
        .output();
    let duration_ms = start.elapsed().as_secs_f64() * 1000.0;

    match result {
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let tail = last_lines(&stderr, 20);
            CommandOutcome {
                passed: output.status.success(),
                duration_ms,
                stderr_tail: tail,
            }
        }
        Err(e) => CommandOutcome {
            passed: false,
            duration_ms,
            stderr_tail: format!("Failed to execute cargo: {}", e),
        },
    }
}

pub fn run_shell_benchmark(
    project_dir: &Path,
    cmd: &str,
    runs: usize,
) -> Result<BenchStats, String> {
    let runs = runs.max(1);

    // 1 warmup run to populate OS caches and JIT/disk buffers
    let warmup = build_shell_command(cmd)
        .current_dir(project_dir)
        .output()
        .map_err(|e| format!("Failed to execute warmup bench command '{}': {}", cmd, e))?;
    if !warmup.status.success() {
        return Err(format!(
            "Benchmark command failed during warmup (exit {:?}): {}",
            warmup.status.code(),
            last_lines(&String::from_utf8_lossy(&warmup.stderr), 10)
        ));
    }

    let mut samples = Vec::with_capacity(runs);
    for i in 0..runs {
        let start = Instant::now();
        let output = build_shell_command(cmd)
            .current_dir(project_dir)
            .output()
            .map_err(|e| format!("Failed to execute bench run {}: {}", i + 1, e))?;
        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        if !output.status.success() {
            return Err(format!(
                "Benchmark command failed on run {} (exit {:?}): {}",
                i + 1,
                output.status.code(),
                last_lines(&String::from_utf8_lossy(&output.stderr), 10)
            ));
        }
        samples.push(elapsed_ms);
    }

    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let min_ms = samples[0];
    let max_ms = samples[samples.len() - 1];
    let mean_ms = samples.iter().sum::<f64>() / samples.len() as f64;
    let median_ms = if samples.len() % 2 == 1 {
        samples[samples.len() / 2]
    } else {
        (samples[samples.len() / 2 - 1] + samples[samples.len() / 2]) / 2.0
    };
    let p95_idx = ((samples.len() as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(samples.len() - 1);
    let p95_ms = samples[p95_idx];

    Ok(BenchStats {
        runs,
        min_ms,
        median_ms,
        mean_ms,
        p95_ms,
        max_ms,
    })
}

#[cfg(windows)]
fn build_shell_command(cmd: &str) -> Command {
    let mut c = Command::new("cmd");
    c.arg("/C").arg(cmd);
    c
}

#[cfg(not(windows))]
fn build_shell_command(cmd: &str) -> Command {
    let mut c = Command::new("sh");
    c.arg("-c").arg(cmd);
    c
}

pub fn discover_release_binaries(project_dir: &Path) -> Vec<BinaryArtifact> {
    let release_dir = project_dir.join("target").join("release");
    let entries = match fs::read_dir(&release_dir) {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };

    let exe_ext = std::env::consts::EXE_EXTENSION;
    let mut artifacts = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => n,
            None => continue,
        };
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if matches!(ext, "d" | "pdb" | "rlib" | "rmeta" | "lib" | "exp" | "a") {
            continue;
        }

        let is_binary = if !exe_ext.is_empty() {
            ext.eq_ignore_ascii_case(exe_ext)
        } else {
            is_unix_executable(&path)
        };

        if is_binary {
            if let Ok(meta) = fs::metadata(&path) {
                artifacts.push(BinaryArtifact {
                    name: name.to_string(),
                    size_bytes: meta.len(),
                });
            }
        }
    }

    artifacts.sort_by(|a, b| a.name.cmp(&b.name));
    artifacts
}

#[cfg(unix)]
fn is_unix_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_unix_executable(_path: &Path) -> bool {
    false
}

fn last_lines(s: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}

pub fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[derive(Debug, Clone)]
pub struct DoctorReport {
    pub os: String,
    pub arch: String,
    pub roa_version: String,
    pub cargo_version: Option<String>,
    pub rustc_version: Option<String>,
    pub clippy_available: bool,
    pub git_version: Option<String>,
    pub msvc_linker: bool,
    pub gcc_version: Option<String>,
    pub clang_version: Option<String>,
    pub hint: Option<String>,
}

impl DoctorReport {
    pub fn to_json(&self) -> JsonValue {
        let opt_str = |v: &Option<String>| match v {
            Some(s) => JsonValue::String(s.clone()),
            None => JsonValue::Null,
        };
        JsonValue::obj(vec![
            ("os", JsonValue::String(self.os.clone())),
            ("arch", JsonValue::String(self.arch.clone())),
            ("roa_version", JsonValue::String(self.roa_version.clone())),
            ("cargo_version", opt_str(&self.cargo_version)),
            ("rustc_version", opt_str(&self.rustc_version)),
            ("clippy_available", JsonValue::Bool(self.clippy_available)),
            ("git_version", opt_str(&self.git_version)),
            ("msvc_linker", JsonValue::Bool(self.msvc_linker)),
            ("gcc_version", opt_str(&self.gcc_version)),
            ("clang_version", opt_str(&self.clang_version)),
            ("hint", opt_str(&self.hint)),
            (
                "zero_compiler_features",
                JsonValue::Array(vec![
                    JsonValue::String("scan".to_string()),
                    JsonValue::String("portability".to_string()),
                    JsonValue::String("snapshot".to_string()),
                    JsonValue::String("rollback".to_string()),
                    JsonValue::String("profile_suggest".to_string()),
                    JsonValue::String("doctor".to_string()),
                ]),
            ),
            (
                "baseline_and_gate_ready",
                JsonValue::Bool(self.cargo_version.is_some()),
            ),
        ])
    }

    pub fn format_human(&self) -> String {
        self.format_human_lang(Lang::En)
    }

    pub fn format_human_lang(&self, lang: Lang) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "roa doctor (v{} on {}-{})\n",
            self.roa_version, self.os, self.arch
        ));
        out.push_str(&format!(
            "  {}: {} (scan, portability, snapshot, rollback, profile_suggest, mcp)\n",
            t(lang, "zero-compiler tools", "derleyicisiz araclar"),
            t(lang, "READY", "HAZIR")
        ));
        out.push_str(&format!(
            "  cargo:               {}\n",
            self.cargo_version
                .as_deref()
                .unwrap_or_else(|| t(lang, "NOT FOUND", "BULUNAMADI"))
        ));
        out.push_str(&format!(
            "  rustc:               {}\n",
            self.rustc_version
                .as_deref()
                .unwrap_or_else(|| t(lang, "NOT FOUND", "BULUNAMADI"))
        ));
        out.push_str(&format!(
            "  clippy:              {}\n",
            if self.clippy_available {
                t(lang, "READY", "HAZIR")
            } else {
                t(lang, "NOT FOUND", "BULUNAMADI")
            }
        ));
        if self.os == "windows" {
            out.push_str(&format!(
                "  msvc link.exe:       {}\n",
                if self.msvc_linker {
                    t(lang, "FOUND", "BULUNDU")
                } else {
                    t(lang, "NOT FOUND", "BULUNAMADI")
                }
            ));
        }
        out.push_str(&format!(
            "  gcc / cc:            {}\n",
            self.gcc_version
                .as_deref()
                .unwrap_or_else(|| t(lang, "NOT FOUND", "BULUNAMADI"))
        ));
        out.push_str(&format!(
            "  clang:               {}\n",
            self.clang_version
                .as_deref()
                .unwrap_or_else(|| t(lang, "NOT FOUND", "BULUNAMADI"))
        ));
        out.push_str(&format!(
            "  git:                 {}\n",
            self.git_version.as_deref().unwrap_or_else(|| t(
                lang,
                "NOT FOUND (optional; snapshots work without Git)",
                "BULUNAMADI (istege bagli; yedekleme Git olmadan calisir)"
            ))
        ));
        out.push_str(&format!(
            "  baseline/gate:       {}\n",
            if self.cargo_version.is_some() {
                t(lang, "YES", "HAZIR")
            } else {
                t(
                    lang,
                    "NO (install Rust toolchain for target project builds/tests)",
                    "HAYIR (hedef projeyi derlemek/test etmek icin Rust toolchain kurun)",
                )
            }
        ));
        if let Some(ref hint) = self.hint {
            let localized_hint = if lang == Lang::Tr {
                if self.os == "windows" && !self.msvc_linker && self.gcc_version.is_some() {
                    "MSVC link.exe bulunamadi ancak gcc kurulu: Rust projelerini derlemek icin `stable-x86_64-pc-windows-gnu` kullanin."
                } else if self.os == "windows" && !self.msvc_linker {
                    "Windows'ta C linker bulunamadi: Visual Studio Build Tools (C++) veya MinGW-w64 + gnu Rust toolchain kurun."
                } else {
                    "C linker (`cc`/`gcc`/`clang`) bulunamadi: build-essential (Linux) veya Xcode Command Line Tools (macOS) kurun."
                }
            } else {
                hint.as_str()
            };
            out.push_str(&format!(
                "  {}:                {}\n",
                t(lang, "hint", "ipucu"),
                localized_hint
            ));
        }
        out
    }
}

pub fn run_doctor() -> DoctorReport {
    let os = std::env::consts::OS.to_string();
    let cargo_version = probe_version("cargo", &["--version"]);
    let rustc_version = probe_version("rustc", &["--version"]);
    let clippy_available = probe_version("cargo", &["clippy", "--version"]).is_some();
    let git_version = probe_version("git", &["--version"]);
    let msvc_linker = os == "windows" && Command::new("link").arg("/?").output().is_ok();
    let gcc_version = probe_version("gcc", &["--version"])
        .or_else(|| probe_version("cc", &["--version"]));
    let clang_version = probe_version("clang", &["--version"]);

    let hint = if os == "windows" && !msvc_linker && gcc_version.is_some() {
        Some(
            "MSVC link.exe not found, but gcc is installed: use `stable-x86_64-pc-windows-gnu` toolchain to build Rust projects."
                .to_string(),
        )
    } else if os == "windows" && !msvc_linker && gcc_version.is_none() && clang_version.is_none() {
        Some(
            "No C linker found on Windows: install Visual Studio Build Tools (C++ workload) or MinGW-w64 + gnu Rust toolchain."
                .to_string(),
        )
    } else if os != "windows" && gcc_version.is_none() && clang_version.is_none() {
        Some(
            "No C linker (`cc`/`gcc`/`clang`) found: install build-essential (Linux) or Xcode Command Line Tools (macOS)."
                .to_string(),
        )
    } else {
        None
    };

    DoctorReport {
        os,
        arch: std::env::consts::ARCH.to_string(),
        roa_version: env!("CARGO_PKG_VERSION").to_string(),
        cargo_version,
        rustc_version,
        clippy_available,
        git_version,
        msvc_linker,
        gcc_version,
        clang_version,
        hint,
    }
}

fn probe_version(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let first = text.lines().next()?.trim();
    if first.is_empty() {
        None
    } else {
        Some(first.to_string())
    }
}
