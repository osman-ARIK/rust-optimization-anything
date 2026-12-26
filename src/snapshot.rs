use crate::i18n::{t, Lang};
use crate::json::JsonValue;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const ROA_DIR: &str = ".roa";
const SNAPSHOTS_DIR: &str = "snapshots";
const MANIFEST_FILE: &str = "manifest.json";
const FILES_DIR: &str = "files";

#[derive(Debug, Clone)]
pub struct SnapshotInfo {
    pub id: String,
    pub label: String,
    pub timestamp_unix: u64,
    pub file_count: usize,
}

impl SnapshotInfo {
    pub fn to_json(&self) -> JsonValue {
        JsonValue::obj(vec![
            ("id", JsonValue::String(self.id.clone())),
            ("label", JsonValue::String(self.label.clone())),
            (
                "timestamp_unix",
                JsonValue::Number(self.timestamp_unix as f64),
            ),
            ("file_count", JsonValue::Number(self.file_count as f64)),
        ])
    }

    pub fn format_human(&self) -> String {
        self.format_human_lang(Lang::En)
    }

    pub fn format_human_lang(&self, lang: Lang) -> String {
        format!(
            "{}: {} (label: {}, {} {})\n",
            t(lang, "Snapshot saved", "Yedek kaydedildi"),
            self.id,
            self.label,
            self.file_count,
            t(lang, "files", "dosya")
        )
    }
}

#[derive(Debug, Clone)]
pub struct RollbackReport {
    pub snapshot_id: String,
    pub restored_files: Vec<String>,
    pub safety_snapshot_id: Option<String>,
}

impl RollbackReport {
    pub fn to_json(&self) -> JsonValue {
        let safety = match &self.safety_snapshot_id {
            Some(s) => JsonValue::String(s.clone()),
            None => JsonValue::Null,
        };
        JsonValue::obj(vec![
            ("snapshot_id", JsonValue::String(self.snapshot_id.clone())),
            (
                "restored_count",
                JsonValue::Number(self.restored_files.len() as f64),
            ),
            (
                "restored_files",
                JsonValue::Array(
                    self.restored_files
                        .iter()
                        .map(|f| JsonValue::String(f.clone()))
                        .collect(),
                ),
            ),
            ("safety_snapshot_id", safety),
        ])
    }

    pub fn format_human(&self) -> String {
        self.format_human_lang(Lang::En)
    }

    pub fn format_human_lang(&self, lang: Lang) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "{}: {} ({} {})\n",
            t(lang, "Rolled back to snapshot", "Yedege geri donuldu"),
            self.snapshot_id,
            self.restored_files.len(),
            t(lang, "files restored", "dosya geri yuklendi")
        ));
        if let Some(ref safety) = self.safety_snapshot_id {
            out.push_str(&format!(
                "{}: {} (`roa rollback --id {}`)\n",
                t(
                    lang,
                    "Safety snapshot of previous state",
                    "Onceki halin guvenlik yedegi"
                ),
                safety,
                safety
            ));
        }
        out
    }
}

pub fn create_snapshot(project_dir: &Path, label: &str) -> Result<SnapshotInfo, String> {
    if !project_dir.exists() {
        return Err(format!("Path does not exist: {}", project_dir.display()));
    }

    let root_canon = project_dir
        .canonicalize()
        .unwrap_or_else(|_| project_dir.to_path_buf());
    let clean_label = sanitize_label(label);
    let ts = current_unix_timestamp();

    let snaps_root = root_canon.join(ROA_DIR).join(SNAPSHOTS_DIR);
    fs::create_dir_all(&snaps_root)
        .map_err(|e| format!("Failed to create {}: {}", snaps_root.display(), e))?;

    let mut id = format!("{}-{}", ts, clean_label);
    let mut counter = 1usize;
    while snaps_root.join(&id).exists() {
        id = format!("{}-{}-{}", ts, clean_label, counter);
        counter += 1;
    }

    let snap_dir = snaps_root.join(&id);
    let files_root = snap_dir.join(FILES_DIR);
    fs::create_dir_all(&files_root)
        .map_err(|e| format!("Failed to create {}: {}", files_root.display(), e))?;

    let mut rel_files = Vec::new();
    collect_snapshot_files(&root_canon, &root_canon, &mut rel_files)?;
    rel_files.sort();

    for rel in &rel_files {
        let src = join_rel(&root_canon, rel);
        let dst = join_rel(&files_root, rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create {}: {}", parent.display(), e))?;
        }
        fs::copy(&src, &dst).map_err(|e| {
            format!(
                "Failed to copy {} to snapshot {}: {}",
                src.display(),
                dst.display(),
                e
            )
        })?;
    }

    let manifest = JsonValue::obj(vec![
        ("id", JsonValue::String(id.clone())),
        ("label", JsonValue::String(clean_label.clone())),
        ("timestamp_unix", JsonValue::Number(ts as f64)),
        (
            "files",
            JsonValue::Array(
                rel_files
                    .iter()
                    .map(|f| JsonValue::String(f.clone()))
                    .collect(),
            ),
        ),
    ]);
    let manifest_path = snap_dir.join(MANIFEST_FILE);
    fs::write(&manifest_path, manifest.to_pretty_string())
        .map_err(|e| format!("Failed to write {}: {}", manifest_path.display(), e))?;

    Ok(SnapshotInfo {
        id,
        label: clean_label,
        timestamp_unix: ts,
        file_count: rel_files.len(),
    })
}

pub fn list_snapshots(project_dir: &Path) -> Result<Vec<SnapshotInfo>, String> {
    let snaps_root = project_dir.join(ROA_DIR).join(SNAPSHOTS_DIR);
    if !snaps_root.exists() {
        return Ok(Vec::new());
    }

    let entries = fs::read_dir(&snaps_root)
        .map_err(|e| format!("Failed to read {}: {}", snaps_root.display(), e))?;
    let mut infos = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let manifest_path = path.join(MANIFEST_FILE);
        if !manifest_path.exists() {
            continue;
        }
        if let Ok(content) = fs::read_to_string(&manifest_path) {
            if let Ok(json) = JsonValue::parse(&content) {
                let id = json
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                let label = json
                    .get("label")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                let timestamp_unix = json
                    .get("timestamp_unix")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let file_count = json
                    .get("files")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                if !id.is_empty() {
                    infos.push(SnapshotInfo {
                        id,
                        label,
                        timestamp_unix,
                        file_count,
                    });
                }
            }
        }
    }

    infos.sort_by(|a, b| {
        b.timestamp_unix
            .cmp(&a.timestamp_unix)
            .then_with(|| b.id.cmp(&a.id))
    });
    Ok(infos)
}

pub fn rollback_snapshot(
    project_dir: &Path,
    snapshot_id: Option<&str>,
) -> Result<RollbackReport, String> {
    let target_id = match snapshot_id {
        Some(id) => id.to_string(),
        None => {
            let list = list_snapshots(project_dir)?;
            if list.is_empty() {
                return Err(
                    "No snapshots found. Run `roa baseline` or `roa snapshot` first.".to_string(),
                );
            }
            // Prefer newest non-safety snapshot so repeated `roa rollback` doesn't ping-pong
            list.iter()
                .find(|s| s.label != "pre-rollback")
                .or_else(|| list.first())
                .map(|s| s.id.clone())
                .ok_or_else(|| "No snapshots found.".to_string())?
        }
    };

    let snap_dir = project_dir.join(ROA_DIR).join(SNAPSHOTS_DIR).join(&target_id);
    let manifest_path = snap_dir.join(MANIFEST_FILE);
    let files_root = snap_dir.join(FILES_DIR);
    if !manifest_path.exists() {
        return Err(format!("Snapshot '{}' not found.", target_id));
    }

    let manifest_text = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("Failed to read {}: {}", manifest_path.display(), e))?;
    let manifest = JsonValue::parse(&manifest_text)
        .map_err(|e| format!("Corrupt manifest {}: {}", manifest_path.display(), e))?;
    let files = manifest
        .get("files")
        .and_then(|v| v.as_array())
        .ok_or_else(|| format!("Manifest '{}' is missing 'files' array.", target_id))?;

    // Save a safety snapshot of the current state before restoring
    let safety = create_snapshot(project_dir, "pre-rollback").ok();

    let mut restored_files = Vec::new();
    for entry in files {
        let Some(rel) = entry.as_str() else {
            continue;
        };
        let src = join_rel(&files_root, rel);
        let dst = join_rel(project_dir, rel);
        if !src.exists() {
            return Err(format!(
                "Snapshot '{}' is missing backed up file: {}",
                target_id, rel
            ));
        }
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create {}: {}", parent.display(), e))?;
        }
        fs::copy(&src, &dst)
            .map_err(|e| format!("Failed to restore {}: {}", dst.display(), e))?;
        restored_files.push(rel.to_string());
    }

    Ok(RollbackReport {
        snapshot_id: target_id,
        restored_files,
        safety_snapshot_id: safety.map(|s| s.id),
    })
}

fn collect_snapshot_files(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), String> {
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
            collect_snapshot_files(root, &path, out)?;
        } else {
            let is_rs = path.extension().and_then(|e| e.to_str()) == Some("rs");
            let is_cargo = matches!(name, "Cargo.toml" | "Cargo.lock");
            if is_rs || is_cargo {
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push(rel);
            }
        }
    }
    Ok(())
}

fn join_rel(base: &Path, rel: &str) -> PathBuf {
    let mut path = base.to_path_buf();
    for segment in rel.split('/') {
        if !segment.is_empty() {
            path.push(segment);
        }
    }
    path
}

fn sanitize_label(label: &str) -> String {
    let cleaned: String = label
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "manual".to_string()
    } else {
        cleaned
    }
}

fn current_unix_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
