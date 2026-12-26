#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Tr,
}

impl Lang {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "en" | "english" | "en-us" | "en-gb" => Ok(Lang::En),
            "tr" | "turkish" | "türkçe" | "turkce" | "tr-tr" => Ok(Lang::Tr),
            other => Err(format!(
                "Invalid language '{}' (expected 'en' or 'tr')",
                other
            )),
        }
    }

    pub fn from_env() -> Self {
        match std::env::var("ROA_LANG") {
            Ok(v) => Self::parse(&v).unwrap_or(Lang::En),
            Err(_) => Lang::En,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Tr => "tr",
        }
    }
}

pub fn t(lang: Lang, en: &'static str, tr: &'static str) -> &'static str {
    match lang {
        Lang::En => en,
        Lang::Tr => tr,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_supported_languages_and_translates() {
        assert_eq!(Lang::parse("en").unwrap(), Lang::En);
        assert_eq!(Lang::parse("EN").unwrap(), Lang::En);
        assert_eq!(Lang::parse("tr").unwrap(), Lang::Tr);
        assert_eq!(Lang::parse("Turkish").unwrap(), Lang::Tr);
        assert!(Lang::parse("de").is_err());

        assert_eq!(t(Lang::En, "Summary", "Özet"), "Summary");
        assert_eq!(t(Lang::Tr, "Summary", "Özet"), "Özet");
    }
}
