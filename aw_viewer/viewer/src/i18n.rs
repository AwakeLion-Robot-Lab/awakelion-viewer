#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    En,
    Zh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Dark,
    Light,
}

const LOCALE_STORAGE_KEY: &str = "awakelionLocale";
const THEME_STORAGE_KEY: &str = "awakelionTheme";

impl Locale {
    pub fn load_initial() -> Self {
        if let Some(saved) = load_storage(LOCALE_STORAGE_KEY) {
            return match saved.as_str() {
                "zh" => Self::Zh,
                _ => Self::En,
            };
        }
        let browser_zh = web_sys::window()
            .and_then(|w| w.navigator().language())
            .is_some_and(|lang| lang.to_ascii_lowercase().starts_with("zh"));
        if browser_zh { Self::Zh } else { Self::En }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::En => Self::Zh,
            Self::Zh => Self::En,
        }
    }

    pub fn pick<'a>(self, en: &'a str, zh: &'a str) -> &'a str {
        match self {
            Self::En => en,
            Self::Zh => zh,
        }
    }

    pub fn apply(self) {
        let code = match self {
            Self::En => "en",
            Self::Zh => "zh-CN",
        };
        set_html_attr("lang", code);
    }

    pub fn apply_and_persist(self) {
        self.apply();
        let stored = match self {
            Self::En => "en",
            Self::Zh => "zh",
        };
        save_storage(LOCALE_STORAGE_KEY, stored);
    }
}

impl Theme {
    pub fn load_initial() -> Self {
        match load_storage(THEME_STORAGE_KEY).as_deref() {
            Some("light") => Self::Light,
            _ => Self::Dark,
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    pub fn apply(self) {
        set_html_attr("data-theme", self.as_str());
    }

    pub fn apply_and_persist(self) {
        self.apply();
        save_storage(THEME_STORAGE_KEY, self.as_str());
    }
}

fn load_storage(key: &str) -> Option<String> {
    web_sys::window()?
        .local_storage()
        .ok()
        .flatten()?
        .get_item(key)
        .ok()
        .flatten()
}

fn save_storage(key: &str, value: &str) {
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.set_item(key, value);
    }
}

fn set_html_attr(name: &str, value: &str) {
    if let Some(root) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
    {
        let _ = root.set_attribute(name, value);
    }
}
