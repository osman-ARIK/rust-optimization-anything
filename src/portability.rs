use crate::i18n::Lang;
use crate::json::JsonValue;
use crate::scanner::{
    sanitize_rust_line, Finding, FormatOptions, ScanReport, ScanSummary, Severity,
};
use crate::toml_lite::{strip_comment as strip_toml_comment, DependencyEntry, TomlDoc};
use std::fs;
use std::path::{Path, PathBuf};

const UNIX_ONLY_APIS: &[&str] = &[
    "std::os::unix",
    "libc::fork",
    "nix::",
    "termios::",
    "signal_hook",
];

const WINDOWS_ONLY_APIS: &[&str] = &[
    "std::os::windows",
    "winapi::",
    "windows::Win32",
    "windows_sys::",
];

const UNIX_SHELLS: &[&str] = &[
    "Command::new(\"sh\")",
    "Command::new(\"bash\")",
    "Command::new(\"/bin/sh\")",
    "Command::new(\"/bin/bash\")",
];

const WINDOWS_SHELLS: &[&str] = &[
    "Command::new(\"cmd\")",
    "Command::new(\"cmd.exe\")",
    "Command::new(\"powershell\")",
    "Command::new(\"powershell.exe\")",
];

const HARDCODED_OS_PATHS: &[&str] = &[
    "\"/tmp/",
    "\"/etc/",
    "\"/usr/",
    "\"/var/",
    "\"/home/",
    "\"C:\\\\",
    "\"C:/",
];

const UNIX_ONLY_CRATES: &[&str] = &["nix", "termios", "tikv-jemallocator", "jemallocator"];
const WINDOWS_ONLY_CRATES: &[&str] = &["winapi", "windows", "windows-sys"];
const NATIVE_LINKER_CRATES: &[&str] = &["openssl", "openssl-sys"];

pub fn scan_portability(root: &Path) -> Result<ScanReport, String> {
    if !root.exists() {
        return Err(format!("Path does not exist: {}", root.display()));
    }

    let root_canon = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut files = Vec::new();
    collect_files(&root_canon, &mut files)?;

    let mut findings = Vec::new();
    let mut files_scanned = 0usize;

    for path in &files {
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let rel = make_relative(&root_canon, path);

        if file_name == "Cargo.toml" {
            if let Ok(content) = fs::read_to_string(path) {
                files_scanned += 1;
                scan_cargo_portability(&rel, &content, &mut findings);
            }
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            if let Ok(content) = fs::read_to_string(path) {
                files_scanned += 1;
                scan_rust_portability(&rel, &content, &mut findings);
            }
        }
    }

    findings.sort_by(|a, b| {
        a.severity
            .cmp(&b.severity)
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.line.cmp(&b.line))
    });

    let mut high = 0;
    let mut medium = 0;
    let mut low = 0;
    for f in &findings {
        match f.severity {
            Severity::High => high += 1,
            Severity::Medium => medium += 1,
            Severity::Low => low += 1,
        }
    }

    Ok(ScanReport {
        root: display_path(&root_canon),
        files_scanned,
        summary: ScanSummary {
            total: findings.len(),
            high,
            medium,
            low,
        },
        findings,
    })
}

pub fn format_portability_human(report: &ScanReport, opts: &FormatOptions) -> String {
    format_portability_human_lang(report, opts, Lang::En)
}

pub fn format_portability_human_lang(
    report: &ScanReport,
    opts: &FormatOptions,
    lang: Lang,
) -> String {
    let mut out = report.format_human_with_options_lang(opts, lang);
    if out.starts_with("roa scan:") {
        out = out.replacen("roa scan:", "roa portability:", 1);
    }
    out
}

pub fn format_portability_markdown(report: &ScanReport) -> String {
    report
        .format_markdown()
        .replacen(
            "# rust-optimization-anything (`roa`) Scan Report",
            "# rust-optimization-anything (`roa`) Portability Report",
            1,
        )
}

pub fn portability_to_json(report: &ScanReport) -> JsonValue {
    report.to_json()
}

fn scan_cargo_portability(rel: &str, content: &str, findings: &mut Vec<Finding>) {
    let doc = TomlDoc::parse(content);
    let deps = doc.unconditional_dependencies();
    if deps.is_empty() {
        return;
    }

    for dep in &deps {
        let line = find_dependency_line(content, dep);
        let snippet = if dep.is_subtable {
            format!("[{}]", dep.section)
        } else {
            format!("{} = ...", dep.name)
        };

        if UNIX_ONLY_CRATES.contains(&dep.name.as_str()) {
            findings.push(Finding {
                id: "PORT-006",
                category: "cargo-deps",
                severity: Severity::Medium,
                file: rel.to_string(),
                line,
                message: format!(
                    "Unix-only crate `{}` under unconditional `[{}]`",
                    dep.name, dep.section
                ),
                suggestion: "Move it under `[target.'cfg(unix)'.dependencies]` so Windows builds succeed".to_string(),
                snippet: snippet.clone(),
            });
        } else if WINDOWS_ONLY_CRATES.contains(&dep.name.as_str()) {
            findings.push(Finding {
                id: "PORT-006",
                category: "cargo-deps",
                severity: Severity::Medium,
                file: rel.to_string(),
                line,
                message: format!(
                    "Windows-only crate `{}` under unconditional `[{}]`",
                    dep.name, dep.section
                ),
                suggestion: "Move it under `[target.'cfg(windows)'.dependencies]` so Linux/macOS builds succeed".to_string(),
                snippet: snippet.clone(),
            });
        }

        if NATIVE_LINKER_CRATES.contains(&dep.name.as_str()) {
            findings.push(Finding {
                id: "PORT-007",
                category: "native-linker",
                severity: Severity::Medium,
                file: rel.to_string(),
                line,
                message: format!(
                    "Native OpenSSL dependency `{}` often breaks Windows/cross-platform builds",
                    dep.name
                ),
                suggestion: "Prefer pure-Rust `rustls` or `native-tls` (or vendor OpenSSL only when required)".to_string(),
                snippet,
            });
        }
    }
}

fn find_dependency_line(content: &str, dep: &DependencyEntry) -> usize {
    let mut current_section = String::new();
    for (idx, raw_line) in content.lines().enumerate() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let inner = line.trim_start_matches('[').trim_end_matches(']').trim();
            current_section = inner.to_string();
            if dep.is_subtable && current_section == dep.section {
                return idx + 1;
            }
            continue;
        }
        if !dep.is_subtable && current_section == dep.section {
            if let Some((raw_key, _)) = line.split_once('=') {
                let key = raw_key
                    .trim()
                    .split('.')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'');
                if key == dep.name {
                    return idx + 1;
                }
            }
        }
    }
    1
}

fn scan_rust_portability(rel: &str, content: &str, findings: &mut Vec<Finding>) {
    let mut brace_depth: usize = 0;
    let mut cfg_guard_depths: Vec<usize> = Vec::new();
    let mut pending_cfg_guard = false;
    let mut pending_cfg_item = false;
    let mut block_comment_depth: usize = 0;
    let mut in_cfg_test = false;
    let mut cfg_test_depth: Option<usize> = None;

    let file_has_home = content.contains("\"HOME\"");
    let file_has_userprofile = content.contains("\"USERPROFILE\"");
    let has_home_fallback = file_has_home && file_has_userprofile;

    for (idx, raw_line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();

        // Strip line and block comments while preserving string literals (needed for paths/shells)
        let code = sanitize_rust_line(raw_line, &mut block_comment_depth, false);
        let code_trimmed = code.trim();

        if code_trimmed.starts_with("#[cfg(test)]") {
            in_cfg_test = true;
            cfg_test_depth = None;
            continue;
        }
        if in_cfg_test {
            let opens = code.chars().filter(|&c| c == '{').count();
            let closes = code.chars().filter(|&c| c == '}').count();
            if cfg_test_depth.is_none() && opens > 0 {
                cfg_test_depth = Some(brace_depth);
            }
            brace_depth = brace_depth.saturating_add(opens).saturating_sub(closes);
            if let Some(d) = cfg_test_depth {
                if brace_depth <= d {
                    in_cfg_test = false;
                    cfg_test_depth = None;
                }
            }
            continue;
        }

        if code_trimmed.is_empty() {
            continue;
        }

        // Detect inner file-level cfg guard `#![cfg(unix)]` / `#![cfg(windows)]`
        if is_os_cfg_inner_attr(code_trimmed) {
            return;
        }

        // Detect outer item/block cfg guard `#[cfg(unix)]`, `#[cfg(windows)]`, `#[cfg(target_os = ...)]`
        if is_os_cfg_attr(code_trimmed) {
            pending_cfg_guard = true;
            pending_cfg_item = true;
            continue;
        }

        let guarded = !cfg_guard_depths.is_empty() || pending_cfg_item;

        if !guarded {
            // PORT-001: Unguarded Unix-only APIs
            for api in UNIX_ONLY_APIS {
                if code.contains(api) {
                    findings.push(Finding {
                        id: "PORT-001",
                        category: "os-api",
                        severity: Severity::High,
                        file: rel.to_string(),
                        line: line_no,
                        message: format!(
                            "Unix-only API `{}` used without `#[cfg(unix)]` guard",
                            api
                        ),
                        suggestion: "Gate with `#[cfg(unix)]` and provide a `#[cfg(windows)]` fallback or cross-platform crate".to_string(),
                        snippet: truncate_snippet(trimmed),
                    });
                    break;
                }
            }

            // PORT-002: Unguarded Windows-only APIs
            for api in WINDOWS_ONLY_APIS {
                if code.contains(api) {
                    findings.push(Finding {
                        id: "PORT-002",
                        category: "os-api",
                        severity: Severity::High,
                        file: rel.to_string(),
                        line: line_no,
                        message: format!(
                            "Windows-only API `{}` used without `#[cfg(windows)]` guard",
                            api
                        ),
                        suggestion: "Gate with `#[cfg(windows)]` and provide a `#[cfg(unix)]` fallback or cross-platform crate".to_string(),
                        snippet: truncate_snippet(trimmed),
                    });
                    break;
                }
            }

            // PORT-003: Hardcoded shell invocations
            let hit_unix_shell = UNIX_SHELLS.iter().any(|s| code.contains(s));
            let hit_win_shell = WINDOWS_SHELLS.iter().any(|s| code.contains(s));
            if hit_unix_shell || hit_win_shell {
                let kind = if hit_unix_shell { "Unix shell" } else { "Windows shell" };
                findings.push(Finding {
                    id: "PORT-003",
                    category: "shell",
                    severity: Severity::High,
                    file: rel.to_string(),
                    line: line_no,
                    message: format!("Hardcoded {} invocation without `#[cfg(...)]` guard", kind),
                    suggestion: "Use `#[cfg(windows)] Command::new(\"cmd\").arg(\"/C\")` and `#[cfg(not(windows))] Command::new(\"sh\").arg(\"-c\")`, or invoke the target binary directly".to_string(),
                    snippet: truncate_snippet(trimmed),
                });
            }

            // PORT-004: Hardcoded OS-specific paths
            if HARDCODED_OS_PATHS.iter().any(|p| code.contains(p)) {
                findings.push(Finding {
                    id: "PORT-004",
                    category: "paths",
                    severity: Severity::Medium,
                    file: rel.to_string(),
                    line: line_no,
                    message: "Hardcoded OS-specific file path literal".to_string(),
                    suggestion: "Use `std::env::temp_dir()`, `PathBuf::join(...)`, or platform-standard directories".to_string(),
                    snippet: truncate_snippet(trimmed),
                });
            }

            // PORT-005: OS-specific home env var without fallback
            if !has_home_fallback
                && (code.contains("env::var(\"HOME\")")
                    || code.contains("env::var_os(\"HOME\")")
                    || code.contains("env::var(\"USERPROFILE\")")
                    || code.contains("env::var_os(\"USERPROFILE\")"))
            {
                findings.push(Finding {
                    id: "PORT-005",
                    category: "env",
                    severity: Severity::Medium,
                    file: rel.to_string(),
                    line: line_no,
                    message: "OS-specific home directory env var used without fallback (`HOME` / `USERPROFILE`)".to_string(),
                    suggestion: "Check `HOME` with fallback to `USERPROFILE` (or vice versa) for cross-platform support".to_string(),
                    snippet: truncate_snippet(trimmed),
                });
            }
        }

        // Track braces and cfg guard scope
        for ch in code.chars() {
            if ch == '{' {
                brace_depth += 1;
                if pending_cfg_guard {
                    cfg_guard_depths.push(brace_depth);
                    pending_cfg_guard = false;
                }
            } else if ch == '}' {
                if let Some(&top) = cfg_guard_depths.last() {
                    if brace_depth == top {
                        cfg_guard_depths.pop();
                    }
                }
                brace_depth = brace_depth.saturating_sub(1);
            }
        }

        if pending_cfg_item && !code_trimmed.starts_with("#[") {
            if code_trimmed.ends_with(';') || !pending_cfg_guard {
                pending_cfg_item = false;
                pending_cfg_guard = false;
            } else {
                pending_cfg_item = false;
            }
        }
    }
}

fn is_os_cfg_attr(line: &str) -> bool {
    if !line.starts_with("#[cfg(") && !line.starts_with("#[cfg_attr(") {
        return false;
    }
    line.contains("unix")
        || line.contains("windows")
        || line.contains("target_os")
        || line.contains("target_family")
}

fn is_os_cfg_inner_attr(line: &str) -> bool {
    if !line.starts_with("#![cfg(") {
        return false;
    }
    line.contains("unix")
        || line.contains("windows")
        || line.contains("target_os")
        || line.contains("target_family")
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("Failed to read directory {}: {}", dir.display(), e))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if path.is_dir() {
            if matches!(name, "target" | ".git" | "node_modules" | ".roa") {
                continue;
            }
            collect_files(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

fn truncate_snippet(s: &str) -> String {
    if s.chars().count() <= 100 {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(97).collect();
        out.push_str("...");
        out
    }
}

fn make_relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn display_path(path: &Path) -> String {
    let s = path.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        stripped.to_string()
    } else {
        s.to_string()
    }
}
