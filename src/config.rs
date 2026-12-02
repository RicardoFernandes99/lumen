use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct Account {
    pub server: String,
    pub username: String,
    pub password: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub account: Option<Account>,
    pub opensubtitles_key: String,
    pub subdl_key: String,
    /// Our own language codes (see `LANGUAGES`), in priority order.
    pub sub_langs: Vec<String>,
    /// GPU decoding (copy-back + yuv420p conversion, see mpv.rs)
    pub hwdec: bool,
    /// subtitle size, 1.0 = normal
    pub sub_scale: f32,
    /// preferred audio language code ("" = the stream's default)
    pub audio_lang: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            account: None,
            opensubtitles_key: String::new(),
            subdl_key: String::new(),
            sub_langs: vec!["pt-PT".into(), "pt-BR".into(), "en".into()],
            hwdec: false,
            sub_scale: 1.0,
            audio_lang: String::new(),
        }
    }
}

pub fn app_dir() -> PathBuf {
    let d = dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("ferrotv");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn subs_dir() -> PathBuf {
    let d = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("ferrotv").join("subs");
    let _ = std::fs::create_dir_all(&d);
    d
}

impl Config {
    fn path() -> PathBuf {
        app_dir().join("config.json")
    }
    pub fn load() -> Config {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) {
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), s);
        }
    }
}

/// A subtitle language and how each provider spells it.
pub struct Lang {
    pub code: &'static str,
    pub name: &'static str,
    /// OpenSubtitles.com REST API code (lowercase).
    pub opensubtitles: &'static str,
    /// SubDL API code (uppercase).
    pub subdl: &'static str,
}

pub const LANGUAGES: &[Lang] = &[
    Lang { code: "pt-PT", name: "Português (Portugal)", opensubtitles: "pt-pt", subdl: "PT" },
    Lang { code: "pt-BR", name: "Português (Brasil)", opensubtitles: "pt-br", subdl: "BR_PT" },
    Lang { code: "en", name: "English", opensubtitles: "en", subdl: "EN" },
    Lang { code: "es", name: "Español", opensubtitles: "es", subdl: "ES" },
    Lang { code: "fr", name: "Français", opensubtitles: "fr", subdl: "FR" },
    Lang { code: "de", name: "Deutsch", opensubtitles: "de", subdl: "DE" },
    Lang { code: "it", name: "Italiano", opensubtitles: "it", subdl: "IT" },
    Lang { code: "nl", name: "Nederlands", opensubtitles: "nl", subdl: "NL" },
    Lang { code: "pl", name: "Polski", opensubtitles: "pl", subdl: "PL" },
    Lang { code: "ro", name: "Română", opensubtitles: "ro", subdl: "RO" },
    Lang { code: "tr", name: "Türkçe", opensubtitles: "tr", subdl: "TR" },
    Lang { code: "ar", name: "العربية", opensubtitles: "ar", subdl: "AR" },
    Lang { code: "ru", name: "Русский", opensubtitles: "ru", subdl: "RU" },
    Lang { code: "el", name: "Ελληνικά", opensubtitles: "el", subdl: "EL" },
    Lang { code: "sv", name: "Svenska", opensubtitles: "sv", subdl: "SV" },
    Lang { code: "da", name: "Dansk", opensubtitles: "da", subdl: "DA" },
    Lang { code: "no", name: "Norsk", opensubtitles: "no", subdl: "NO" },
    Lang { code: "fi", name: "Suomi", opensubtitles: "fi", subdl: "FI" },
];

pub fn lang(code: &str) -> Option<&'static Lang> {
    LANGUAGES.iter().find(|l| l.code.eq_ignore_ascii_case(code))
}

/// Map a provider's language label back to our code (for display).
pub fn lang_from_provider(provider_code: &str) -> String {
    let p = provider_code.trim();
    for l in LANGUAGES {
        if l.opensubtitles.eq_ignore_ascii_case(p) || l.subdl.eq_ignore_ascii_case(p) || l.code.eq_ignore_ascii_case(p) {
            return l.code.to_string();
        }
    }
    let low = p.to_lowercase();
    if low.contains("brazil") {
        return "pt-BR".into();
    }
    if low.contains("portug") {
        return "pt-PT".into();
    }
    p.to_string()
}
