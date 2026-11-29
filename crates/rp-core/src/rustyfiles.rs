//! "Match rustyfiles": the companion file manager's appearance settings, read from its own
//! `settings.toml` (`%APPDATA%\rustyfiles`). Only the few keys rustypad shares are read, each one
//! on its own, so a newer or older rustyfiles never breaks this.

use crate::settings::{BackdropPref, ThemePref};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct RustyfilesLook {
    pub theme: Option<ThemePref>,
    pub backdrop: Option<BackdropPref>,
    /// "#RRGGBB" when rustyfiles has a colour of its own.
    pub accent_color: Option<String>,
    /// "system" or a locale code.
    pub language: Option<String>,
}

impl RustyfilesLook {
    /// `None` when rustyfiles is not installed (no settings file).
    pub fn load() -> Option<Self> {
        let text = std::fs::read_to_string(crate::paths::rustyfiles_settings_file()?).ok()?;
        Some(Self::parse(&text))
    }

    pub fn parse(text: &str) -> Self {
        let Ok(t) = text.parse::<toml::Table>() else {
            return Self::default();
        };
        let s = |k: &str| t.get(k).and_then(|v| v.as_str()).map(str::to_string);
        Self {
            theme: s("theme").and_then(|v| toml::Value::String(v).try_into().ok()),
            // rustyfiles' experimental "glass" has no counterpart here: Mica is the nearest
            backdrop: s("backdrop").and_then(
                |v| {
                    if v == "glass" { Some(BackdropPref::Mica) } else { toml::Value::String(v).try_into().ok() }
                },
            ),
            accent_color: s("accent_color").filter(|c| c.starts_with('#') && c.len() == 7),
            language: s("language").map(|l| if l == "tr" { "tr-TR".into() } else { l }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_shared_keys_only() {
        let look = RustyfilesLook::parse(
            "theme = \"dark\"\nbackdrop = \"micaalt\"\naccent_color = \"#ff6a1a\"\nlanguage = \"pl-PL\"\ndock = true\n",
        );
        assert_eq!(look.theme, Some(ThemePref::Dark));
        assert_eq!(look.backdrop, Some(BackdropPref::MicaAlt));
        assert_eq!(look.accent_color.as_deref(), Some("#ff6a1a"));
        assert_eq!(look.language.as_deref(), Some("pl-PL"));
    }

    #[test]
    fn unknown_values_are_ignored() {
        let look = RustyfilesLook::parse("theme = \"sepia\"\nbackdrop = \"glass\"\naccent_color = \"\"\n");
        assert_eq!((look.theme, look.backdrop, look.accent_color), (None, Some(BackdropPref::Mica), None));
    }
}
