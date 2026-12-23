//! Every string the interface shows, in English and French. The OS language
//! picks one unless the settings do; English is the default.

use std::cell::Cell;
use std::sync::OnceLock;

use crate::category::Category;

/// A text with a number in it, "{n}": for one, and for several.
pub type Counted = [&'static str; 2];

pub struct Strings {
    pub pick_folder: &'static str,
    pub pick_folder_hint: &'static str,
    pub free_of: &'static str,
    pub why_fast: &'static str,
    pub why_walk_admin: &'static str,
    pub why_walk_fs: &'static str,
    pub why_walk_os: &'static str,
    pub admin_hint: &'static str,
    pub restart_admin: &'static str,
    pub no_drives: &'static str,
    pub scanning: &'static str,
    pub files: &'static str,
    pub folders: &'static str,
    pub file_one: &'static str,
    pub folder_one: &'static str,
    pub size: &'static str,
    pub elapsed: &'static str,
    pub cancel: &'static str,
    pub stopping: &'static str,
    pub scan_failed: &'static str,
    pub back: &'static str,
    pub rescan: &'static str,
    pub denied: Counted,
    pub denied_hint: &'static str,
    pub up: &'static str,
    pub empty_folder: &'static str,
    pub weightless: &'static str,
    pub share: &'static str,
    pub more_items: Counted,
    pub modified_on: &'static str,
    pub open_in_files: &'static str,
    pub copy_path: &'static str,
    pub zoom_in: &'static str,
    pub small_items: Counted,
    pub categories: [&'static str; Category::COUNT],
    pub units: [&'static str; 5],
    pub minimize: &'static str,
    pub maximize: &'static str,
    pub restore: &'static str,
    pub close: &'static str,
    pub home_title: &'static str,
    pub free: &'static str,
    pub result_kept: &'static str,
    pub name: &'static str,
    pub total_in: &'static str,
    pub scanned: &'static str,
    pub tab_folders: &'static str,
    pub tab_biggest: &'static str,
    pub search: &'static str,
    pub searching: &'static str,
    pub found: Counted,
    pub found_none: &'static str,
    pub top_of: &'static str,
    pub all_types: &'static str,
    pub no_ext: &'static str,
    pub settings: &'static str,
    pub theme: &'static str,
    pub theme_base: &'static str,
    pub theme_og: &'static str,
    pub language: &'static str,
    pub lang_auto: &'static str,
    pub more_drives: Counted,
    pub trash: &'static str,
    pub trash_ask: &'static str,
    pub trash_note: &'static str,
    pub trash_busy: &'static str,
    pub trash_failed: &'static str,
    pub trash_stopped: &'static str,
    pub trash_partly: &'static str,
    pub trash_cancelled: &'static str,
    pub trash_root: &'static str,
    pub trash_protected: &'static str,
    pub trash_changed: &'static str,
    pub trash_no_name: &'static str,
    pub trash_no_reason: &'static str,
}

/// The text for this OS: Windows, macOS, then Linux and the rest.
const fn os(windows: &'static str, mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(windows) {
        windows
    } else if cfg!(target_os = "macos") {
        mac
    } else {
        other
    }
}

pub static EN: Strings = Strings {
    pick_folder: "Pick a folder",
    pick_folder_hint: "a share, a USB stick",
    free_of: "{free} free of {total}",
    why_fast: "fatshame reads the NTFS file table directly: a whole drive in seconds.",
    why_walk_admin: "fatshame walks every folder. Run it as administrator to read the NTFS file table directly, many times faster.",
    why_walk_fs: "This file system has no NTFS file table, so fatshame walks every folder.",
    why_walk_os: "fatshame walks every folder with all your CPU cores. The table-reading fast scan exists for NTFS drives on Windows.",
    admin_hint: os(
        "Running as administrator makes drive scans much faster.",
        "macOS hides some folders from apps. Allow Full Disk Access in System Settings, then reopen fatshame.",
        "Running as administrator makes drive scans much faster.",
    ),
    restart_admin: os("Restart as administrator", "Allow Full Disk Access", "Restart as administrator"),
    no_drives: "No drive found. Pick a folder instead.",
    scanning: "Scanning {name}",
    files: "Files",
    folders: "Folders",
    file_one: "file",
    folder_one: "folder",
    size: "Size",
    elapsed: "Time",
    cancel: "Cancel",
    stopping: "Stopping",
    scan_failed: "The scan stopped",
    back: "Drives",
    rescan: "Rescan",
    denied: ["{n} folder locked", "{n} folders locked"],
    denied_hint: os(
        "These folders could not be read, so their size is a lower bound. Run as administrator to read them.",
        "These folders could not be read, so their size is a lower bound. Allow Full Disk Access in System Settings to read them.",
        "These folders could not be read, so their size is a lower bound. Your user has no right to read them.",
    ),
    up: "Up a level",
    empty_folder: "This folder is empty.",
    weightless: "Nothing here takes any space.",
    share: "{p} of {name}",
    more_items: ["{n} more item", "{n} more items"],
    modified_on: "Modified {d}",
    open_in_files: os("Show in Explorer", "Show in Finder", "Show in file manager"),
    copy_path: "Copy path",
    zoom_in: "Zoom in",
    small_items: ["{n} small item", "{n} small items"],
    categories: [
        "Video", "Images", "Audio", "Archives", "Code", "Programs", "Documents", "System", "Other",
    ],
    units: ["B", "KB", "MB", "GB", "TB"],
    minimize: "Minimize",
    maximize: "Maximize",
    restore: "Restore",
    close: "Close",
    home_title: "Which drive do you want to scan?",
    free: "{n} free",
    result_kept: "result ready",
    name: "Name",
    total_in: "in {files}",
    scanned: "scanned in {time}",
    tab_folders: "Folders",
    tab_biggest: "Biggest files",
    search: "Search in {name}",
    searching: "Searching",
    found: ["{n} result", "{n} results"],
    found_none: "Nothing by that name here.",
    top_of: "The {n} biggest of {files}",
    all_types: "All types",
    no_ext: "no extension",
    settings: "Settings",
    theme: "Theme",
    theme_base: "Dark",
    theme_og: "OG",
    language: "Language",
    lang_auto: "System",
    more_drives: ["{n} more", "{n} more"],
    trash: os("Move to Recycle Bin", "Move to Trash", "Move to trash"),
    trash_ask: os("Move this to the Recycle Bin?", "Move this to the Trash?", "Move this to the trash?"),
    trash_note: os("The space comes back once you empty the Recycle Bin.", "The space comes back once you empty the Trash.", "The space comes back once you empty the trash."),
    trash_busy: "Moving",
    trash_failed: "It stayed where it was",
    trash_stopped: "The move stopped",
    trash_partly: "Part of this folder may be gone already. Rescan to see what is left.",
    trash_cancelled: "You stopped it. If some of it had already gone, a rescan shows what is left.",
    trash_root: "This is the folder you scanned: fatshame only moves what it holds.",
    trash_protected: "The system needs this one: fatshame leaves it alone.",
    trash_changed: "It is no longer on the disk as the scan saw it. Rescan first.",
    trash_no_name: "Its name cannot be handed to the trash. Remove it from the file manager.",
    trash_no_reason: "The system did not move it and gave no reason.",
};

pub static FR: Strings = Strings {
    pick_folder: "Choisir un dossier",
    pick_folder_hint: "un partage, une clé USB",
    free_of: "{free} libres sur {total}",
    why_fast: "fatshame lit directement la table des fichiers NTFS : un disque entier en quelques secondes.",
    why_walk_admin: "fatshame parcourt chaque dossier. Lance-le en administrateur pour lire directement la table NTFS, bien plus vite.",
    why_walk_fs: "Ce système de fichiers n'a pas de table NTFS, fatshame parcourt donc chaque dossier.",
    why_walk_os: "fatshame parcourt chaque dossier sur tous tes cœurs. L'analyse rapide par la table existe pour les disques NTFS sous Windows.",
    admin_hint: os(
        "En administrateur, l'analyse d'un disque est bien plus rapide.",
        "macOS cache certains dossiers aux apps. Autorise l'accès complet au disque dans Réglages, puis rouvre fatshame.",
        "En administrateur, l'analyse d'un disque est bien plus rapide.",
    ),
    restart_admin: os("Relancer en administrateur", "Autoriser l'accès complet", "Relancer en administrateur"),
    no_drives: "Aucun disque trouvé. Choisis plutôt un dossier.",
    scanning: "Analyse de {name}",
    files: "Fichiers",
    folders: "Dossiers",
    file_one: "fichier",
    folder_one: "dossier",
    size: "Taille",
    elapsed: "Temps",
    cancel: "Annuler",
    stopping: "Arrêt en cours",
    scan_failed: "L'analyse s'est arrêtée",
    back: "Disques",
    rescan: "Relancer",
    denied: ["{n} dossier verrouillé", "{n} dossiers verrouillés"],
    denied_hint: os(
        "Ces dossiers n'ont pas pu être lus, leur taille est donc un minimum. Lance en administrateur pour les lire.",
        "Ces dossiers n'ont pas pu être lus, leur taille est donc un minimum. Autorise l'accès complet au disque dans Réglages pour les lire.",
        "Ces dossiers n'ont pas pu être lus, leur taille est donc un minimum. Ton utilisateur n'a pas le droit de les lire.",
    ),
    up: "Dossier parent",
    empty_folder: "Ce dossier est vide.",
    weightless: "Rien ici ne prend de place.",
    share: "{p} de {name}",
    more_items: ["{n} autre élément", "{n} autres éléments"],
    modified_on: "Modifié le {d}",
    open_in_files: os("Afficher dans l'Explorateur", "Afficher dans le Finder", "Afficher dans le gestionnaire de fichiers"),
    copy_path: "Copier le chemin",
    zoom_in: "Zoomer",
    small_items: ["{n} petit élément", "{n} petits éléments"],
    categories: [
        "Vidéo", "Images", "Audio", "Archives", "Code", "Programmes", "Documents", "Système", "Autres",
    ],
    units: ["o", "Ko", "Mo", "Go", "To"],
    minimize: "Réduire",
    maximize: "Agrandir",
    restore: "Restaurer",
    close: "Fermer",
    home_title: "Quel disque veux-tu analyser ?",
    free: "{n} libres",
    result_kept: "résultat prêt",
    name: "Nom",
    total_in: "dans {files}",
    scanned: "analysé en {time}",
    tab_folders: "Dossiers",
    tab_biggest: "Plus gros fichiers",
    search: "Rechercher dans {name}",
    searching: "Recherche",
    found: ["{n} résultat", "{n} résultats"],
    found_none: "Rien de ce nom ici.",
    top_of: "Les {n} plus gros sur {files}",
    all_types: "Tous les types",
    no_ext: "sans extension",
    settings: "Réglages",
    theme: "Thème",
    theme_base: "Sombre",
    theme_og: "OG",
    language: "Langue",
    lang_auto: "Système",
    more_drives: ["{n} autre", "{n} autres"],
    trash: "Mettre à la corbeille",
    trash_ask: "Mettre ceci à la corbeille ?",
    trash_note: "L'espace se libère quand tu vides la corbeille.",
    trash_busy: "Déplacement",
    trash_failed: "Rien n'a bougé",
    trash_stopped: "Le déplacement s'est arrêté",
    trash_partly: "Une partie de ce dossier est peut-être déjà partie. Relance l'analyse pour voir ce qu'il reste.",
    trash_cancelled: "Tu l'as arrêté. Si une partie était déjà partie, relancer l'analyse montre ce qu'il reste.",
    trash_root: "C'est le dossier analysé : fatshame ne déplace que ce qu'il contient.",
    trash_protected: "Le système en a besoin : fatshame n'y touche pas.",
    trash_changed: "Il n'est plus sur le disque tel que l'analyse l'a vu. Relance d'abord l'analyse.",
    trash_no_name: "Son nom ne passe pas dans la corbeille. Supprime-le depuis le gestionnaire de fichiers.",
    trash_no_reason: "Le système ne l'a pas déplacé et n'a pas dit pourquoi.",
};

/// The language picked in the settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    /// The system's.
    #[default]
    Auto,
    En,
    Fr,
}

impl Lang {
    pub fn key(self) -> &'static str {
        match self {
            Lang::Auto => "auto",
            Lang::En => "en",
            Lang::Fr => "fr",
        }
    }

    pub fn from_key(s: &str) -> Option<Lang> {
        [Lang::Auto, Lang::En, Lang::Fr].into_iter().find(|l| l.key() == s)
    }
}

thread_local! {
    /// Only the UI thread writes text.
    static FRENCH: Cell<bool> = const { Cell::new(false) };
}

pub fn set(lang: Lang) {
    static SYSTEM: OnceLock<bool> = OnceLock::new();
    let french = match lang {
        Lang::Fr => true,
        Lang::En => false,
        Lang::Auto => *SYSTEM.get_or_init(|| sys_locale::get_locale().is_some_and(|l| l.to_ascii_lowercase().starts_with("fr"))),
    };
    FRENCH.set(french);
}

pub fn t() -> &'static Strings {
    if is_french() { &FR } else { &EN }
}

pub fn is_french() -> bool {
    FRENCH.get()
}

/// French keeps the singular for 0 and 1.
fn is_one(n: u64) -> bool {
    if is_french() { n <= 1 } else { n == 1 }
}

/// `forms` with the number `n` in it.
pub fn counted(forms: Counted, n: u64) -> String {
    forms[usize::from(!is_one(n))].replace("{n}", &crate::fmt::count(n))
}

/// "1 file", "3 files".
pub fn files(n: u64) -> String {
    let word = if is_one(n) { t().file_one.to_owned() } else { t().files.to_lowercase() };
    format!("{} {word}", crate::fmt::count(n))
}

pub fn folders(n: u64) -> String {
    let word = if is_one(n) { t().folder_one.to_owned() } else { t().folders.to_lowercase() };
    format!("{} {word}", crate::fmt::count(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_is_not_several() {
        for (lang, says) in [(Lang::En, ["0 folders locked", "1 folder locked", "2 folders locked"]), (Lang::Fr, ["0 dossier verrouillé", "1 dossier verrouillé", "2 dossiers verrouillés"])] {
            set(lang);
            assert_eq!([0, 1, 2].map(|n| counted(t().denied, n)), says);
            for forms in [t().denied, t().more_items, t().small_items, t().more_drives, t().found] {
                assert!(forms.iter().all(|s| s.contains("{n}")), "{forms:?}");
            }
        }
    }
}
