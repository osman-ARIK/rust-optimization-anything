use std::collections::BTreeMap;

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

    pub fn dependency_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        for section in ["dependencies", "dev-dependencies", "build-dependencies"] {
            if let Some(entries) = self.sections.get(section) {
                for key in entries.keys() {
                    if !names.contains(key) {
                        names.push(key.clone());
                    }
                }
            }
        }
        names
    }
}

fn strip_comment(line: &str) -> &str {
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
}
