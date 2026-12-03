//! Embedded Project Fluent (`.ftl`) localization for all 29 CIRIS languages.
//!
//! All 29 `.ftl` files in `assets/strings/` are compiled in via `include_str!`
//! so lookups are synchronous and identical across native tests and wasm.
//! Missing keys fall back to English, then to `⟨key⟩`.

use fluent::{FluentArgs, FluentBundle, FluentResource};
use serde::Serialize;
use unic_langid::LanguageIdentifier;

/// The 29 CIRIS languages: `(bcp47, endonym, english_name)`.
pub const LANGS: [(&str, &str, &str); 29] = [
    ("en", "English", "English"),
    ("am", "አማርኛ", "Amharic"),
    ("ar", "العربية", "Arabic"),
    ("bn", "বাংলা", "Bengali"),
    ("de", "Deutsch", "German"),
    ("es", "Español", "Spanish"),
    ("fa", "فارسی", "Persian"),
    ("fr", "Français", "French"),
    ("ha", "Hausa", "Hausa"),
    ("hi", "हिन्दी", "Hindi"),
    ("id", "Bahasa Indonesia", "Indonesian"),
    ("it", "Italiano", "Italian"),
    ("ja", "日本語", "Japanese"),
    ("ko", "한국어", "Korean"),
    ("mr", "मराठी", "Marathi"),
    ("my", "မြန်မာ", "Burmese"),
    ("pa", "ਪੰਜਾਬੀ", "Punjabi"),
    ("pt", "Português", "Portuguese"),
    ("ru", "Русский", "Russian"),
    ("sw", "Kiswahili", "Swahili"),
    ("ta", "தமிழ்", "Tamil"),
    ("te", "తెలుగు", "Telugu"),
    ("th", "ไทย", "Thai"),
    ("tr", "Türkçe", "Turkish"),
    ("uk", "Українська", "Ukrainian"),
    ("ur", "اردو", "Urdu"),
    ("vi", "Tiếng Việt", "Vietnamese"),
    ("yo", "Yorùbá", "Yoruba"),
    ("zh", "中文", "Chinese"),
];

const FALLBACK: usize = 0;
const RTL_LANGS: [&str; 3] = ["ar", "fa", "ur"];

pub fn is_rtl(code: &str) -> bool {
    RTL_LANGS.contains(&code)
}

macro_rules! ftl_source {
    ($code:literal) => {
        (
            $code,
            include_str!(concat!("../../../assets/strings/", $code, ".ftl")),
        )
    };
}

const SOURCES: [(&str, &str); 29] = [
    ftl_source!("en"),
    ftl_source!("am"),
    ftl_source!("ar"),
    ftl_source!("bn"),
    ftl_source!("de"),
    ftl_source!("es"),
    ftl_source!("fa"),
    ftl_source!("fr"),
    ftl_source!("ha"),
    ftl_source!("hi"),
    ftl_source!("id"),
    ftl_source!("it"),
    ftl_source!("ja"),
    ftl_source!("ko"),
    ftl_source!("mr"),
    ftl_source!("my"),
    ftl_source!("pa"),
    ftl_source!("pt"),
    ftl_source!("ru"),
    ftl_source!("sw"),
    ftl_source!("ta"),
    ftl_source!("te"),
    ftl_source!("th"),
    ftl_source!("tr"),
    ftl_source!("uk"),
    ftl_source!("ur"),
    ftl_source!("vi"),
    ftl_source!("yo"),
    ftl_source!("zh"),
];

#[derive(Clone, Debug, Serialize)]
pub struct LangOption {
    pub code: &'static str,
    pub endonym: &'static str,
    pub english: &'static str,
    pub rtl: bool,
}

pub fn lang_options() -> Vec<LangOption> {
    LANGS
        .iter()
        .map(|&(code, endonym, english)| LangOption {
            code,
            endonym,
            english,
            rtl: is_rtl(code),
        })
        .collect()
}

/// Active localization bundles.
pub struct Localization {
    bundles: Vec<FluentBundle<FluentResource>>,
    active: usize,
}

impl Default for Localization {
    fn default() -> Self {
        Self::new()
    }
}

impl Localization {
    pub fn new() -> Self {
        let mut bundles = Vec::with_capacity(SOURCES.len());
        for (code, src) in SOURCES {
            let langid: LanguageIdentifier = code.parse().unwrap_or_else(|_| "en".parse().unwrap());
            let mut bundle = FluentBundle::new(vec![langid]);
            bundle.set_use_isolating(false);
            if let Ok(res) = FluentResource::try_new(src.to_string()) {
                let _ = bundle.add_resource(res);
            }
            bundles.push(bundle);
        }
        Self { bundles, active: 0 }
    }

    pub fn code(&self) -> &'static str {
        LANGS[self.active].0
    }

    pub fn is_rtl(&self) -> bool {
        is_rtl(self.code())
    }

    pub fn set_lang(&mut self, code: &str) -> bool {
        if let Some(idx) = LANGS.iter().position(|(c, _, _)| *c == code) {
            self.active = idx;
            true
        } else {
            false
        }
    }

    pub fn t(&self, key: &str) -> String {
        self.t_args(key, None)
    }

    pub fn t_args(&self, key: &str, args: Option<&FluentArgs>) -> String {
        for idx in [self.active, FALLBACK] {
            if let Some(bundle) = self.bundles.get(idx) {
                if let Some(msg) = bundle.get_message(key) {
                    if let Some(pattern) = msg.value() {
                        let mut errors = Vec::new();
                        let val = bundle.format_pattern(pattern, args, &mut errors);
                        if !val.is_empty() {
                            return val.into_owned();
                        }
                    }
                }
            }
        }
        format!("⟨{key}⟩")
    }
}
