use std::collections::BTreeMap;

const UNCONDITIONAL_DEP_SECTIONS: &[&str] = &[
    "dependencies",
    "workspace.dependencies",
    "build-dependencies",
    "dev-dependencies",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyEntry {
    pub name: String,
    pub section: String,
    pub is_subtable: bool,
}

#[derive(Debug, Clone, Default)]
pub struct TomlDoc {
    pub sections: BTreeMap<String, BTreeMap<String, String>>,
}

impl TomlDoc {
    pub fn parse(content: &str) -> Self {
        let mut sections: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        let mut current = String::new();

        for raw_line in content.lines() {
            let line = strip_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                let inner = line.trim_start_matches('[').trim_end_matches(']').trim();
                current = inner.to_string();
                sections.entry(current.clone()).or_default();
                continue;
            }
            if let Some((key, val)) = line.split_once('=') {
                let key = key.trim().trim_matches('"').to_string();
                let val = val.trim().to_string();
                sections.entry(current.clone()).or_default().insert(key, val);
            }
        }

        Self { sections }
    }

    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.sections
            .get(section)
            .and_then(|s| s.get(key))
            .map(|s| s.as_str())
    }

    pub fn get_unquoted(&self, section: &str, key: &str) -> Option<&str> {
        self.get(section, key)
            .map(|v| v.trim().trim_matches('"').trim_matches('\''))
    }

    pub fn package_name(&self) -> Option<&str> {
        self.get_unquoted("package", "name")
    }

    pub fn has_workspace(&self) -> bool {
        self.sections.contains_key("workspace")
    }

    pub fn release_lto(&self) -> Option<&str> {
        self.get_unquoted("profile.release", "lto")
    }

    pub fn release_codegen_units(&self) -> Option<&str> {
        self.get_unquoted("profile.release", "codegen-units")
    }

    pub fn release_opt_level(&self) -> Option<&str> {
        self.get_unquoted("profile.release", "opt-level")
    }

    pub fn release_strip(&self) -> Option<&str> {
        self.get_unquoted("profile.release", "strip")
    }

    pub fn release_panic(&self) -> Option<&str> {
        self.get_unquoted("profile.release", "panic")
    }

    pub fn release_debug(&self) -> Option<&str> {
        self.get_unquoted("profile.release", "debug")
    }

    pub fn unconditional_dependencies(&self) -> Vec<DependencyEntry> {
        let mut deps = Vec::new();
        for (section, entries) in &self.sections {
            if UNCONDITIONAL_DEP_SECTIONS.contains(&section.as_str()) {
                for raw_key in entries.keys() {
                    let name = extract_dep_key_name(raw_key);
                    if name.is_empty() {
                        continue;
                    }
                    if !deps
                        .iter()
                        .any(|d: &DependencyEntry| d.name == name && d.section == *section)
                    {
                        deps.push(DependencyEntry {
                            name: name.to_string(),
                            section: section.clone(),
                            is_subtable: false,
                        });
                    }
                }
            } else if let Some(name) = extract_subtable_dep_name(section) {
                deps.push(DependencyEntry {
                    name,
                    section: section.clone(),
                    is_subtable: true,
                });
            }
        }
        deps
    }

    pub fn dependency_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        for dep in self.unconditional_dependencies() {
            if !names.contains(&dep.name) {
                names.push(dep.name);
            }
        }
        names.sort();
        names
    }
}

fn extract_dep_key_name(raw_key: &str) -> &str {
    raw_key
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
}

fn extract_subtable_dep_name(section: &str) -> Option<String> {
    for base in UNCONDITIONAL_DEP_SECTIONS {
        if let Some(rest) = section.strip_prefix(base) {
            if let Some(sub) = rest.strip_prefix('.') {
                let name = extract_dep_key_name(sub);
                if !name.is_empty() {
                    return Some(name.to_string());
                }
            }
        }
    }
    None
}

pub(crate) fn strip_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut prev_escape = false;
    for (idx, ch) in line.char_indices() {
        if in_double {
            if ch == '\\' && !prev_escape {
                prev_escape = true;
                continue;
            }
            if ch == '"' && !prev_escape {
                in_double = false;
            }
            prev_escape = false;
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else {
            match ch {
                '"' => in_double = true,
                '\'' => in_single = true,
                '#' => return &line[..idx],
                _ => {}
            }
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cargo_toml_sections_and_strips_comments() {
        let sample = r#"
[package]
name = "demo" # inline comment
version = "0.1.0"

[dependencies]
serde = "1.0"
# commented = "ignored"
regex = { version = "1.10" }

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
"#;
        let doc = TomlDoc::parse(sample);
        assert_eq!(doc.package_name(), Some("demo"));
        assert_eq!(doc.release_opt_level(), Some("3"));
        assert_eq!(doc.release_lto(), Some("thin"));
        assert_eq!(doc.release_codegen_units(), Some("1"));
        assert_eq!(doc.release_strip(), None);
        assert_eq!(
            doc.dependency_names(),
            vec!["regex".to_string(), "serde".to_string()]
        );
    }

    #[test]
    fn parses_workspace_subtable_and_dotted_dependencies() {
        let sample = r#"
[workspace]
members = ["crates/*"]

[workspace.dependencies]
nix = "0.29"
openssl.version = "0.10"
openssl.features = ["vendored"]

[workspace.dependencies.termios]
version = "0.3"

[dependencies.winapi]
version = "0.3"

[build-dependencies]
openssl-sys = "0.9"

[target.'cfg(unix)'.dependencies]
jemallocator = "0.5"

[target.'cfg(unix)'.dependencies.signal-hook]
version = "0.3"
"#;
        let doc = TomlDoc::parse(sample);
        let deps = doc.unconditional_dependencies();
        assert_eq!(
            deps,
            vec![
                DependencyEntry {
                    name: "openssl-sys".to_string(),
                    section: "build-dependencies".to_string(),
                    is_subtable: false,
                },
                DependencyEntry {
                    name: "winapi".to_string(),
                    section: "dependencies.winapi".to_string(),
                    is_subtable: true,
                },
                DependencyEntry {
                    name: "nix".to_string(),
                    section: "workspace.dependencies".to_string(),
                    is_subtable: false,
                },
                DependencyEntry {
                    name: "openssl".to_string(),
                    section: "workspace.dependencies".to_string(),
                    is_subtable: false,
                },
                DependencyEntry {
                    name: "termios".to_string(),
                    section: "workspace.dependencies.termios".to_string(),
                    is_subtable: true,
                },
            ]
        );
        assert_eq!(
            doc.dependency_names(),
            vec![
                "nix".to_string(),
                "openssl".to_string(),
                "openssl-sys".to_string(),
                "termios".to_string(),
                "winapi".to_string(),
            ]
        );
    }
}
