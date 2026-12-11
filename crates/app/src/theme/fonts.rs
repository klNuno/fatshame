//! Fonts: Segoe UI read from the system on Windows (no bundled fonts there),
//! Inter bundled on macOS and Linux (SIL Open Font License, `assets/fonts`),
//! egui's own fonts behind both for symbols and emoji. A named `semibold`
//! family carries headings and numbers; it falls back to the body face where
//! no semibold file exists.

use egui::{FontDefinitions, FontFamily};

pub const SEMIBOLD: &str = "semibold";

pub fn semibold() -> FontFamily {
    FontFamily::Name(SEMIBOLD.into())
}

pub fn install(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    load_system(&mut defs);
    let body = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let semi = defs.families.entry(semibold()).or_default();
    for name in body {
        if !semi.contains(&name) {
            semi.push(name);
        }
    }
    ctx.set_fonts(defs);
}

#[cfg(windows)]
fn load_system(defs: &mut FontDefinitions) {
    let dir = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "C:\\Windows".into())
        .join("Fonts");
    let mut add = |key: &str, file: &str, family: FontFamily| {
        if let Ok(bytes) = std::fs::read(dir.join(file)) {
            defs.font_data.insert(key.into(), egui::FontData::from_owned(bytes).into());
            defs.families.entry(family).or_default().push(key.into());
        }
    };
    add("segoe-semibold", "seguisb.ttf", semibold());
    add("segoe", "segoeui.ttf", FontFamily::Proportional);
    add("segoe-symbol", "seguisym.ttf", FontFamily::Proportional);
    add("consolas", "consola.ttf", FontFamily::Monospace);
    add("segoe-symbol-mono", "seguisym.ttf", FontFamily::Monospace);
}

#[cfg(not(windows))]
fn load_system(defs: &mut FontDefinitions) {
    // First in each family, egui's default fonts after them.
    let mut add = |key: &str, bytes: &'static [u8], family: FontFamily| {
        defs.font_data.insert(key.into(), egui::FontData::from_static(bytes).into());
        defs.families.entry(family).or_default().insert(0, key.into());
    };
    add("inter-semibold", include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"), semibold());
    add("inter", include_bytes!("../../assets/fonts/Inter-Regular.ttf"), FontFamily::Proportional);
}
