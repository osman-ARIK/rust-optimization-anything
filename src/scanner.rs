use crate::i18n::{t, Lang};
use crate::json::JsonValue;
use crate::toml_lite::TomlDoc;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    High,
    Medium,
    Low,
}

impl Severity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Severity::High => "high",
            Severity::Medium => "medium",
            Severity::Low => "low",
        }
    }

    pub fn parse(s: &str) -> Result<Severity, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "high" => Ok(Severity::High),
            "medium" | "med" => Ok(Severity::Medium),
            "low" => Ok(Severity::Low),
            other => Err(format!(
                "Invalid severity '{}' (expected high, medium, or low)",
                other
            )),
        }
    }
}

#[derive(Debug, Clone)]
pub struct FormatOptions {
    pub top: Option<usize>,
    pub min_severity: Option<Severity>,
}

impl Default for FormatOptions {
    fn default() -> Self {
        Self {
            top: Some(25),
            min_severity: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Finding {
    pub id: &'static str,
    pub category: &'static str,
    pub severity: Severity,
    pub file: String,
    pub line: usize,
    pub message: String,
    pub suggestion: String,
    pub snippet: String,
}

impl Finding {
    pub fn to_json(&self) -> JsonValue {
        JsonValue::obj(vec![
            ("id", JsonValue::String(self.id.to_string())),
            ("category", JsonValue::String(self.category.to_string())),
            (
                "severity",
                JsonValue::String(self.severity.as_str().to_string()),
            ),
            ("file", JsonValue::String(self.file.clone())),
            ("line", JsonValue::Number(self.line as f64)),
            ("message", JsonValue::String(self.message.clone())),
            ("suggestion", JsonValue::String(self.suggestion.clone())),
            ("snippet", JsonValue::String(self.snippet.clone())),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct ScanSummary {
    pub total: usize,
    pub high: usize,
    pub medium: usize,
    pub low: usize,
}

#[derive(Debug, Clone)]
pub struct ScanReport {
    pub root: String,
    pub files_scanned: usize,
    pub findings: Vec<Finding>,
    pub summary: ScanSummary,
}

impl ScanReport {
    pub fn to_json(&self) -> JsonValue {
        JsonValue::obj(vec![
            ("root", JsonValue::String(self.root.clone())),
            (
                "files_scanned",
                JsonValue::Number(self.files_scanned as f64),
            ),
            (
                "summary",
                JsonValue::obj(vec![
                    ("total", JsonValue::Number(self.summary.total as f64)),
                    ("high", JsonValue::Number(self.summary.high as f64)),
                    ("medium", JsonValue::Number(self.summary.medium as f64)),
                    ("low", JsonValue::Number(self.summary.low as f64)),
                ]),
            ),
            (
                "findings",
                JsonValue::Array(self.findings.iter().map(|f| f.to_json()).collect()),
            ),
        ])
    }

    pub fn filtered(&self, opts: &FormatOptions) -> ScanReport {
        let mut findings: Vec<Finding> = self
            .findings
            .iter()
            .filter(|f| match opts.min_severity {
                Some(min_sev) => f.severity <= min_sev,
                None => true,
            })
            .cloned()
            .collect();
        if let Some(limit) = opts.top {
            findings.truncate(limit);
        }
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
        ScanReport {
            root: self.root.clone(),
            files_scanned: self.files_scanned,
            summary: ScanSummary {
                total: findings.len(),
                high,
                medium,
                low,
            },
            findings,
        }
    }

    pub fn format_human(&self) -> String {
        self.format_human_with_options_lang(&FormatOptions::default(), Lang::En)
    }

    pub fn format_human_with_options(&self, opts: &FormatOptions) -> String {
        self.format_human_with_options_lang(opts, Lang::En)
    }

    pub fn format_human_with_options_lang(&self, opts: &FormatOptions, lang: Lang) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "roa scan: {} ({} {})\n",
            self.root,
            self.files_scanned,
            t(lang, "files scanned", "dosya tarandi")
        ));
        out.push_str(&format!(
            "{}: {} {} ({} {}, {} {}, {} {})\n",
            t(lang, "Summary", "Ozet"),
            self.summary.total,
            t(lang, "total", "toplam"),
            self.summary.high,
            t(lang, "high", "yuksek"),
            self.summary.medium,
            t(lang, "medium", "orta"),
            self.summary.low,
            t(lang, "low", "dusuk")
        ));

        if self.files_scanned == 0 {
            out.push_str(&format!(
                "\n{}\n",
                t(
                    lang,
                    "No Cargo.toml or .rs source files found in this directory.",
                    "Bu klasorde Cargo.toml veya .rs kaynak dosyasi bulunamadi."
                )
            ));
            return out;
        }

        let matching: Vec<&Finding> = self
            .findings
            .iter()
            .filter(|f| match opts.min_severity {
                Some(min_sev) => f.severity <= min_sev,
                None => true,
            })
            .collect();

        if matching.is_empty() {
            if let Some(min_sev) = opts.min_severity {
                out.push_str(&format!(
                    "\n{} >= {}.\n",
                    t(
                        lang,
                        "No optimization issues at severity",
                        "Bu onem duzeyinde sorun bulunamadi"
                    ),
                    min_sev.as_str().to_uppercase()
                ));
            } else {
                out.push_str(&format!(
                    "\n{}\n",
                    t(
                        lang,
                        "No optimization issues found.",
                        "Optimizasyon sorunu bulunamadi."
                    )
                ));
            }
            return out;
        }

        let shown_count = match opts.top {
            Some(limit) => matching.len().min(limit),
            None => matching.len(),
        };

        out.push('\n');
        for f in matching.iter().take(shown_count) {
            out.push_str(&format!(
                "[{}] {} ({}) {}:{} - {}\n",
                f.severity.as_str().to_uppercase(),
                f.id,
                f.category,
                f.file,
                f.line,
                f.message
            ));
            out.push_str(&format!("  snippet: {}\n", f.snippet));
            out.push_str(&format!("  fix:     {}\n", f.suggestion));
        }

        if shown_count < matching.len() {
            out.push_str(&format!(
                "\n... {} {}\n",
                matching.len() - shown_count,
                t(
                    lang,
                    "more findings (use --all or --out report.md to see all)",
                    "bulgu daha var (tumunu gormek icin --all veya --out roa-rapor.md kullanin)"
                )
            ));
        }

        let hotspots = self.top_hotspots(5);
        if !hotspots.is_empty() {
            out.push_str(&format!(
                "\n{}:\n",
                t(lang, "Top Hotspot Files", "En Sicak Dosyalar")
            ));
            for (file, count) in hotspots {
                out.push_str(&format!("  {:>4}  {}\n", count, file));
            }
        }

        let breakdown = self.rule_breakdown();
        out.push_str("\n--------------------------------------------------\n");
        out.push_str(&format!(
            "{}: {} {} ({} {}, {} {}, {} {}) / {} {}\n",
            t(lang, "Total", "Toplam"),
            self.summary.total,
            t(lang, "findings", "bulgu"),
            self.summary.high,
            t(lang, "high", "yuksek"),
            self.summary.medium,
            t(lang, "medium", "orta"),
            self.summary.low,
            t(lang, "low", "dusuk"),
            self.files_scanned,
            t(lang, "files", "dosya")
        ));
        if !breakdown.is_empty() {
            out.push_str(&format!(
                "{}: {}\n",
                t(lang, "Breakdown", "Dagilim"),
                breakdown
            ));
        }
        out
    }

    pub fn format_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str("# rust-optimization-anything (`roa`) Scan Report\n\n");
        out.push_str(&format!("- **Project:** `{}`\n", self.root));
        out.push_str(&format!("- **Files scanned:** {}\n\n", self.files_scanned));

        out.push_str("## Summary\n\n");
        out.push_str("| Metric | Count |\n| --- | ---: |\n");
        out.push_str(&format!("| Total | {} |\n", self.summary.total));
        out.push_str(&format!("| High | {} |\n", self.summary.high));
        out.push_str(&format!("| Medium | {} |\n", self.summary.medium));
        out.push_str(&format!("| Low | {} |\n\n", self.summary.low));

        let hotspots = self.top_hotspots(10);
        if !hotspots.is_empty() {
            out.push_str("## Top Hotspot Files\n\n");
            out.push_str("| Findings | File |\n| ---: | --- |\n");
            for (file, count) in hotspots {
                out.push_str(&format!("| {} | `{}` |\n", count, file));
            }
            out.push('\n');
        }

        let breakdown = self.rule_breakdown();
        if !breakdown.is_empty() {
            out.push_str("## Rule Breakdown\n\n");
            out.push_str(&format!("{}\n\n", breakdown));
        }

        out.push_str("## All Findings\n\n");
        if self.findings.is_empty() {
            out.push_str("No optimization issues found.\n");
            return out;
        }
        for f in &self.findings {
            out.push_str(&format!(
                "- **[{}] `{}`** ({}) `{}:{}` — {}\n  - Snippet: `{}`\n  - Fix: {}\n",
                f.severity.as_str().to_uppercase(),
                f.id,
                f.category,
                f.file,
                f.line,
                f.message,
                f.snippet.replace('`', "'"),
                f.suggestion
            ));
        }
        out
    }

    fn top_hotspots(&self, limit: usize) -> Vec<(&str, usize)> {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for f in &self.findings {
            *counts.entry(f.file.as_str()).or_insert(0) += 1;
        }
        let mut ranked: Vec<(&str, usize)> = counts.into_iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        ranked.truncate(limit);
        ranked
    }

    fn rule_breakdown(&self) -> String {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for f in &self.findings {
            *counts.entry(f.id).or_insert(0) += 1;
        }
        let mut by_rule: Vec<(&str, usize)> = counts.into_iter().collect();
        by_rule.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        by_rule
            .iter()
            .map(|(id, n)| format!("{}: {}", id, n))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

pub fn scan_project(root: &Path) -> Result<ScanReport, String> {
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
                scan_cargo_toml(path, &rel, &content, &mut findings);
            }
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            if let Ok(content) = fs::read_to_string(path) {
                files_scanned += 1;
                scan_rust_source(&rel, &content, &mut findings);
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

pub fn suggest_release_profile(project_dir: &Path) -> Result<JsonValue, String> {
    let cargo_path = project_dir.join("Cargo.toml");
    if !cargo_path.exists() {
        return Err(format!("Cargo.toml not found in {}", project_dir.display()));
    }
    let content = fs::read_to_string(&cargo_path)
        .map_err(|e| format!("Failed to read {}: {}", cargo_path.display(), e))?;
    let doc = TomlDoc::parse(&content);
    let is_bin = has_binary_target(project_dir, &doc);

    let mut missing = Vec::new();
    let mut snippet_lines = vec!["[profile.release]".to_string()];

    match doc.release_opt_level() {
        Some("3") | Some("s") | Some("z") => {}
        Some(other) => {
            missing.push(JsonValue::String(format!(
                "opt-level is '{}' (consider 3 for speed or \"z\" for size)",
                other
            )));
            snippet_lines.push("opt-level = 3".to_string());
        }
        None => {
            missing.push(JsonValue::String("opt-level (defaults to 3, explicit recommended)".to_string()));
            snippet_lines.push("opt-level = 3".to_string());
        }
    }

    match doc.release_lto() {
        Some("true") | Some("thin") | Some("fat") => {}
        _ => {
            missing.push(JsonValue::String("lto = \"thin\" (or \"fat\" for max runtime speed)".to_string()));
            snippet_lines.push("lto = \"thin\"".to_string());
        }
    }

    if doc.release_codegen_units() != Some("1") {
        missing.push(JsonValue::String("codegen-units = 1".to_string()));
        snippet_lines.push("codegen-units = 1".to_string());
    }

    if is_bin {
        match doc.release_strip() {
            Some("true") | Some("symbols") | Some("debuginfo") => {}
            _ => {
                missing.push(JsonValue::String("strip = true".to_string()));
                snippet_lines.push("strip = true".to_string());
            }
        }
        if doc.release_panic() != Some("abort") {
            missing.push(JsonValue::String("panic = \"abort\"".to_string()));
            snippet_lines.push("panic = \"abort\"".to_string());
        }
    }

    let already_tuned = missing.is_empty();
    let toml_snippet = if already_tuned {
        "# [profile.release] is already well-tuned.".to_string()
    } else {
        snippet_lines.join("\n")
    };

    Ok(JsonValue::obj(vec![
        ("project", JsonValue::String(display_path(project_dir))),
        ("is_binary_crate", JsonValue::Bool(is_bin)),
        ("already_tuned", JsonValue::Bool(already_tuned)),
        ("recommendations", JsonValue::Array(missing)),
        ("suggested_toml", JsonValue::String(toml_snippet)),
    ]))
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

fn has_binary_target(dir: &Path, doc: &TomlDoc) -> bool {
    if doc.sections.contains_key("bin") {
        return true;
    }
    if dir.join("src").join("main.rs").exists() {
        return true;
    }
    let bin_dir = dir.join("src").join("bin");
    bin_dir.is_dir()
}

fn scan_cargo_toml(path: &Path, rel: &str, content: &str, findings: &mut Vec<Finding>) {
    let doc = TomlDoc::parse(content);
    // Workspace roots without a [package] still benefit from [profile.release]
    if !doc.sections.contains_key("package") && !doc.has_workspace() {
        return;
    }

    let profile_line = content
        .lines()
        .position(|l| l.trim() == "[profile.release]")
        .map(|i| i + 1)
        .unwrap_or(1);

    let lto_ok = matches!(doc.release_lto(), Some("true") | Some("thin") | Some("fat"));
    if !lto_ok {
        findings.push(Finding {
            id: "CARGO-001",
            category: "cargo-profile",
            severity: Severity::Medium,
            file: rel.to_string(),
            line: profile_line,
            message: "Missing or disabled LTO in [profile.release]".to_string(),
            suggestion: "Set `lto = \"thin\"` (balanced) or `lto = \"fat\"` (maximum optimization) under [profile.release]".to_string(),
            snippet: doc
                .release_lto()
                .map(|v| format!("lto = {}", v))
                .unwrap_or_else(|| "[profile.release] missing lto".to_string()),
        });
    }

    if doc.release_codegen_units() != Some("1") {
        findings.push(Finding {
            id: "CARGO-002",
            category: "cargo-profile",
            severity: Severity::Medium,
            file: rel.to_string(),
            line: profile_line,
            message: "Missing `codegen-units = 1` in [profile.release]".to_string(),
            suggestion: "Set `codegen-units = 1` under [profile.release] for better cross-module optimization".to_string(),
            snippet: doc
                .release_codegen_units()
                .map(|v| format!("codegen-units = {}", v))
                .unwrap_or_else(|| "[profile.release] missing codegen-units".to_string()),
        });
    }

    let crate_dir = path.parent().unwrap_or_else(|| Path::new("."));
    if has_binary_target(crate_dir, &doc) {
        let strip_ok = matches!(
            doc.release_strip(),
            Some("true") | Some("symbols") | Some("debuginfo")
        );
        let panic_ok = doc.release_panic() == Some("abort");
        if !strip_ok || !panic_ok {
            let mut parts = Vec::new();
            if !strip_ok {
                parts.push("strip = true");
            }
            if !panic_ok {
                parts.push("panic = \"abort\"");
            }
            findings.push(Finding {
                id: "CARGO-003",
                category: "cargo-profile",
                severity: Severity::Low,
                file: rel.to_string(),
                line: profile_line,
                message: format!(
                    "Binary release profile could be smaller/faster (missing: {})",
                    parts.join(", ")
                ),
                suggestion: "Consider setting `strip = true` and `panic = \"abort\"` under [profile.release]".to_string(),
                snippet: "[profile.release]".to_string(),
            });
        }
    }

    if let Some(opt) = doc.release_opt_level() {
        if matches!(opt, "0" | "1" | "2") {
            findings.push(Finding {
                id: "CARGO-004",
                category: "cargo-profile",
                severity: Severity::Low,
                file: rel.to_string(),
                line: profile_line,
                message: format!("Sub-optimal `opt-level = {}` in [profile.release]", opt),
                suggestion: "Set `opt-level = 3` for speed or `opt-level = \"z\"` for binary size".to_string(),
                snippet: format!("opt-level = {}", opt),
            });
        }
    }

    if let Some(dbg) = doc.release_debug() {
        if matches!(dbg, "true" | "2" | "full") {
            findings.push(Finding {
                id: "CARGO-005",
                category: "cargo-profile",
                severity: Severity::Low,
                file: rel.to_string(),
                line: profile_line,
                message: format!("Full debug info enabled in [profile.release] (`debug = {}`)", dbg),
                suggestion: "Set `debug = false` (or `debug = \"line-tables-only\"` if profiling) to reduce binary size".to_string(),
                snippet: format!("debug = {}", dbg),
            });
        }
    }
}

fn scan_rust_source(rel: &str, content: &str, findings: &mut Vec<Finding>) {
    let mut brace_depth: usize = 0;
    let mut loop_depths: Vec<usize> = Vec::new();
    let mut pending_loop = false;
    let mut has_buf_io = false;
    let mut file_io_lines: Vec<(usize, String)> = Vec::new();
    let mut alloc_new_in_loop: Option<(usize, String, usize)> = None;
    let mut block_comment_depth: usize = 0;
    let mut in_cfg_test = false;
    let mut cfg_test_depth: Option<usize> = None;

    for (idx, raw_line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        let code = sanitize_rust_line(raw_line, &mut block_comment_depth, true);
        let code_trimmed = code.trim();

        // Skip #[cfg(test)] mod tests { ... } blocks to avoid noisy test findings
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

        if code.contains("BufReader") || code.contains("BufWriter") {
            has_buf_io = true;
        }

        // Detect loop header starting on this line
        if is_loop_header(code_trimmed) {
            pending_loop = true;
        }

        let in_loop = !loop_depths.is_empty();

        // ALLOC-001: .clone() inside loop (skip explicit Arc::clone / Rc::clone; downgrade cheap handle names)
        if in_loop
            && code.contains(".clone()")
            && !code.contains("Arc::clone(")
            && !code.contains("Rc::clone(")
        {
            let is_cheap = is_likely_cheap_handle_clone(&code);
            let (severity, message) = if is_cheap {
                (
                    Severity::Low,
                    "`.clone()` called inside a loop (likely cheap Arc/channel handle clone)"
                        .to_string(),
                )
            } else {
                (Severity::High, "`.clone()` called inside a loop".to_string())
            };
            findings.push(Finding {
                id: "ALLOC-001",
                category: "allocation",
                severity,
                file: rel.to_string(),
                line: line_no,
                message,
                suggestion: "Borrow (`&T`), reuse a scratch buffer, or move the value instead of cloning per iteration".to_string(),
                snippet: truncate_snippet(trimmed),
            });
        }

        // STR-001: .to_string() or .to_owned() inside loop
        if in_loop && (code.contains(".to_string()") || code.contains(".to_owned()")) {
            findings.push(Finding {
                id: "STR-001",
                category: "allocation",
                severity: Severity::Medium,
                file: rel.to_string(),
                line: line_no,
                message: "`.to_string()`/`.to_owned()` allocates on the heap inside a loop".to_string(),
                suggestion: "Borrow `&str`, use `Cow<'_, str>`, or reuse a cleared `String` buffer".to_string(),
                snippet: truncate_snippet(trimmed),
            });
        }

        // LOCK-001: .lock() or .write() inside loop
        if in_loop && (code.contains(".lock()") || code.contains(".write()")) {
            findings.push(Finding {
                id: "LOCK-001",
                category: "concurrency",
                severity: Severity::High,
                file: rel.to_string(),
                line: line_no,
                message: "Mutex/RwLock acquired inside a loop (`.lock()`/`.write()`)".to_string(),
                suggestion: "Acquire the lock once outside the loop or batch work before locking".to_string(),
                snippet: truncate_snippet(trimmed),
            });
        }

        // ALLOC-002: Vec::new() / String::new() followed by push/push_str inside loop
        if in_loop
            && (code.contains("Vec::new()") || code.contains("String::new()"))
            && !code.contains("with_capacity")
        {
            alloc_new_in_loop = Some((line_no, truncate_snippet(trimmed), brace_depth));
        } else if let Some((alloc_line, ref alloc_snip, alloc_depth)) = alloc_new_in_loop {
            if brace_depth < alloc_depth {
                alloc_new_in_loop = None;
            } else if in_loop && (code.contains(".push(") || code.contains(".push_str(")) {
                findings.push(Finding {
                    id: "ALLOC-002",
                    category: "allocation",
                    severity: Severity::Medium,
                    file: rel.to_string(),
                    line: alloc_line,
                    message: "Growable collection created in a loop without `with_capacity`".to_string(),
                    suggestion: "Pre-allocate with `with_capacity(...)` or hoist the buffer outside the loop and `.clear()` it".to_string(),
                    snippet: alloc_snip.clone(),
                });
                alloc_new_in_loop = None;
            }
        }

        // ALLOC-003: format!( inside loop
        if in_loop && code.contains("format!(") {
            findings.push(Finding {
                id: "ALLOC-003",
                category: "allocation",
                severity: Severity::Medium,
                file: rel.to_string(),
                line: line_no,
                message: "`format!` allocates a new String inside a loop".to_string(),
                suggestion: "Reuse a `String` buffer with `clear()` + `write!(&mut buf, ...)`".to_string(),
                snippet: truncate_snippet(trimmed),
            });
        }

        // ALLOC-004: .collect::<Vec<_>>().iter() / .into_iter() / .len()
        if code.contains(".collect::<Vec<")
            && (code.contains("().iter()")
                || code.contains("().into_iter()")
                || code.contains("().len()"))
        {
            findings.push(Finding {
                id: "ALLOC-004",
                category: "allocation",
                severity: Severity::Medium,
                file: rel.to_string(),
                line: line_no,
                message: "Unnecessary intermediate `Vec` allocation before iterating or calling `.len()`".to_string(),
                suggestion: "Keep the iterator lazy and chain directly or use `.count()` instead of collecting into a `Vec`".to_string(),
                snippet: truncate_snippet(trimmed),
            });
        }

        // COLL-001: Regex::new(
        if code.contains("Regex::new(") {
            findings.push(Finding {
                id: "COLL-001",
                category: "collections-regex",
                severity: Severity::High,
                file: rel.to_string(),
                line: line_no,
                message: "`Regex::new(...)` compiles a regex at runtime".to_string(),
                suggestion: "Cache compiled regexes with `std::sync::OnceLock` or `std::sync::LazyLock`".to_string(),
                snippet: truncate_snippet(trimmed),
            });
        }

        // COLL-002: .remove(0)
        if code.contains(".remove(0)") {
            findings.push(Finding {
                id: "COLL-002",
                category: "collections",
                severity: Severity::Medium,
                file: rel.to_string(),
                line: line_no,
                message: "`.remove(0)` shifts all remaining elements (O(n))".to_string(),
                suggestion: "Use `VecDeque::pop_front()` (O(1)) or `.swap_remove(0)` if order does not matter".to_string(),
                snippet: truncate_snippet(trimmed),
            });
        }

        // COLL-003: .chars().nth(
        if code.contains(".chars().nth(") {
            findings.push(Finding {
                id: "COLL-003",
                category: "collections",
                severity: Severity::Medium,
                file: rel.to_string(),
                line: line_no,
                message: "`.chars().nth(...)` performs O(n) UTF-8 traversal".to_string(),
                suggestion: "Iterate with `.char_indices()` or work on bytes if the input is ASCII".to_string(),
                snippet: truncate_snippet(trimmed),
            });
        }

        // IO-001: println! / eprintln! inside loop
        if in_loop && (code.contains("println!(") || code.contains("eprintln!(")) {
            findings.push(Finding {
                id: "IO-001",
                category: "io",
                severity: Severity::Medium,
                file: rel.to_string(),
                line: line_no,
                message: "`println!`/`eprintln!` inside a loop locks stdout/stderr on every iteration".to_string(),
                suggestion: "Lock stdout once outside the loop and wrap it in a `BufWriter`".to_string(),
                snippet: truncate_snippet(trimmed),
            });
        }

        // IO-002: File::open / File::create without BufReader / BufWriter
        if code.contains("File::open(") || code.contains("File::create(") {
            file_io_lines.push((line_no, truncate_snippet(trimmed)));
        }

        // Update brace depth and loop stack
        for ch in code.chars() {
            if ch == '{' {
                brace_depth += 1;
                if pending_loop {
                    loop_depths.push(brace_depth);
                    pending_loop = false;
                }
            } else if ch == '}' {
                if let Some(&top) = loop_depths.last() {
                    if brace_depth == top {
                        loop_depths.pop();
                    }
                }
                brace_depth = brace_depth.saturating_sub(1);
            }
        }
        if pending_loop && code_trimmed.ends_with(';') {
            pending_loop = false;
        }
    }

    if !has_buf_io {
        for (line_no, snippet) in file_io_lines {
            findings.push(Finding {
                id: "IO-002",
                category: "io",
                severity: Severity::Low,
                file: rel.to_string(),
                line: line_no,
                message: "Unbuffered `File::open`/`File::create` in file without `BufReader`/`BufWriter`".to_string(),
                suggestion: "Wrap the `File` handle in `std::io::BufReader` or `std::io::BufWriter` to reduce syscalls".to_string(),
                snippet,
            });
        }
    }
}

fn is_likely_cheap_handle_clone(code: &str) -> bool {
    const CHEAP_NAMES: &[&str] = &[
        "tx", "rx", "sender", "receiver", "ctx", "ui", "client", "handle",
        "cancelled", "canceled", "status", "shared", "flag", "stop", "done",
        "cancel", "atomic", "notifier", "waker", "shutdown", "token", "signal",
    ];
    let mut rest = code;
    let mut saw_any = false;
    while let Some(pos) = rest.find(".clone()") {
        saw_any = true;
        let before = &rest[..pos];
        let ident: String = before
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        let lower = ident.to_ascii_lowercase();
        let looks_cheap = CHEAP_NAMES.iter().any(|name| {
            lower == *name
                || lower.ends_with(&format!("_{}", name))
                || lower.starts_with(&format!("{}_", name))
        });
        if !looks_cheap {
            return false;
        }
        rest = &rest[pos + ".clone()".len()..];
    }
    saw_any
}

fn is_loop_header(code_trimmed: &str) -> bool {
    if code_trimmed.starts_with("for ")
        || code_trimmed.starts_with("while ")
        || code_trimmed == "loop"
        || code_trimmed.starts_with("loop ")
        || code_trimmed.starts_with("loop{")
    {
        return true;
    }
    if code_trimmed.contains(" for ") && code_trimmed.starts_with('\'') {
        return true;
    }
    if code_trimmed.contains(" while ") && code_trimmed.starts_with('\'') {
        return true;
    }
    if code_trimmed.contains(" loop ") && code_trimmed.starts_with('\'') {
        return true;
    }
    false
}

/// Strips line comments (`//`), block comments (`/* ... */`, including nested),
/// and optionally string/char literal contents from a single line of Rust source.
pub(crate) fn sanitize_rust_line(
    line: &str,
    block_comment_depth: &mut usize,
    strip_strings: bool,
) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;

    while i < bytes.len() {
        if *block_comment_depth > 0 {
            if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                *block_comment_depth += 1;
                i += 2;
            } else if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                *block_comment_depth -= 1;
                if *block_comment_depth == 0 {
                    out.push(' ');
                }
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }

        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            break;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            *block_comment_depth += 1;
            i += 2;
            continue;
        }

        // Raw string literals r#"..."# or r"..."
        if bytes[i] == b'r'
            && i + 1 < bytes.len()
            && (bytes[i + 1] == b'"' || bytes[i + 1] == b'#')
        {
            let mut j = i + 1;
            let mut hashes = 0usize;
            while j < bytes.len() && bytes[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'"' {
                j += 1;
                let mut closed = false;
                while j < bytes.len() {
                    if bytes[j] == b'"' {
                        let mut matched = 0usize;
                        while matched < hashes
                            && j + 1 + matched < bytes.len()
                            && bytes[j + 1 + matched] == b'#'
                        {
                            matched += 1;
                        }
                        if matched == hashes {
                            j += 1 + hashes;
                            closed = true;
                            break;
                        }
                    }
                    j += 1;
                }
                if closed {
                    if strip_strings {
                        out.push_str("\"\"");
                    } else {
                        out.push_str(&line[i..j]);
                    }
                    i = j;
                    continue;
                }
            }
        }

        // Normal string literal "..."
        if bytes[i] == b'"' {
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(bytes.len());
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            if strip_strings {
                out.push_str("\"\"");
            } else {
                out.push_str(&line[start..i]);
            }
            continue;
        }

        // Char literal like '{', '}', '"', or '\''
        if bytes[i] == b'\'' {
            if i + 2 < bytes.len() && bytes[i + 1] != b'\\' && bytes[i + 2] == b'\'' {
                if strip_strings {
                    out.push(' ');
                } else {
                    out.push_str(&line[i..i + 3]);
                }
                i += 3;
                continue;
            }
            if i + 3 < bytes.len() && bytes[i + 1] == b'\\' && bytes[i + 3] == b'\'' {
                if strip_strings {
                    out.push(' ');
                } else {
                    out.push_str(&line[i..i + 4]);
                }
                i += 4;
                continue;
            }
        }

        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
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
    // Strip Windows extended-length prefix \\?\ for readability
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        stripped.to_string()
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_rust_line_handles_block_comments_and_strings() {
        let mut depth = 0;
        assert_eq!(
            sanitize_rust_line("let x = /* std::os::unix */ 1;", &mut depth, false),
            "let x =   1;"
        );
        assert_eq!(depth, 0);

        // Nested and multi-line block comments
        assert_eq!(
            sanitize_rust_line("let a = 1; /* outer /* inner */", &mut depth, false),
            "let a = 1; "
        );
        assert_eq!(depth, 1);
        assert_eq!(
            sanitize_rust_line("std::os::unix::fs::PermissionsExt", &mut depth, false),
            ""
        );
        assert_eq!(depth, 1);
        assert_eq!(
            sanitize_rust_line("still comment */ let b = \"/tmp/çğş\";", &mut depth, false),
            "  let b = \"/tmp/çğş\";"
        );
        assert_eq!(depth, 0);

        // Comment tokens inside strings are preserved when strip_strings=false
        assert_eq!(
            sanitize_rust_line(
                "let p = \"/tmp/*keep*/\"; // trailing",
                &mut depth,
                false
            ),
            "let p = \"/tmp/*keep*/\"; "
        );
        assert_eq!(depth, 0);

        // String contents are stripped when strip_strings=true
        assert_eq!(
            sanitize_rust_line("let p = \"foo.clone()\";", &mut depth, true),
            "let p = \"\";"
        );
    }
}
