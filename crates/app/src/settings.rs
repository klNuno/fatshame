//! What the settings panel holds, one `key=value` a line, in the folder each
//! OS keeps such files in.

use std::path::PathBuf;

use crate::i18n::Lang;
use crate::theme::Theme;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub theme: Theme,
    pub lang: Lang,
}

impl Settings {
    /// The saved settings; the defaults for whatever is missing or unknown.
    pub fn load() -> Settings {
        path().and_then(|p| std::fs::read_to_string(p).ok()).map(|s| Settings::parse(&s)).unwrap_or_default()
    }

    /// Best effort: a read-only home keeps the choice for this run only.
    pub fn save(&self) {
        let Some(path) = path() else { return };
        let saved = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, self.text()));
        if let Err(e) = saved {
            eprintln!("fatshame: {}: {e}", path.display());
        }
    }

    fn text(&self) -> String {
        format!("theme={}\nlang={}\n", self.theme.key(), self.lang.key())
    }

    fn parse(s: &str) -> Settings {
        let mut out = Settings::default();
        for (key, value) in s.lines().filter_map(|l| l.split_once('=')) {
            match key.trim() {
                "theme" => out.theme = Theme::from_key(value.trim()).unwrap_or_default(),
                "lang" => out.lang = Lang::from_key(value.trim()).unwrap_or_default(),
                _ => {}
            }
        }
        out
    }
}

fn path() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = if cfg!(windows) {
        var("APPDATA")?
    } else if cfg!(target_os = "macos") {
        var("HOME")?.join("Library/Application Support")
    } else {
        var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))?
    };
    Some(dir.join("fatshame").join("settings"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_as_saved() {
        for theme in [Theme::Base, Theme::Og] {
            for lang in [Lang::Auto, Lang::En, Lang::Fr] {
                let s = Settings { theme, lang };
                assert_eq!(Settings::parse(&s.text()), s);
            }
        }
    }

    #[test]
    fn a_damaged_file_falls_back_to_the_defaults() {
        assert_eq!(Settings::parse("theme=neon\nlang\n\u{0}=x\r\n"), Settings::default());
        assert_eq!(Settings::parse(""), Settings { theme: Theme::Base, lang: Lang::Auto });
        assert_eq!(Settings::parse("theme = og\r\n").theme, Theme::Og);
    }
}
