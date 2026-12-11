//! Every string the interface shows, in English and French. The OS language
//! picks one at start; English is the default.

use std::sync::OnceLock;

use crate::category::Category;

pub struct Strings {
    pub tagline: &'static str,
    pub pick_folder: &'static str,
    pub pick_folder_hint: &'static str,
    pub free_of: &'static str,
    pub engine_fast: &'static str,
    pub engine_walk: &'static str,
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
    pub scanned_in: &'static str,
    pub denied: &'static str,
    pub denied_hint: &'static str,
    pub col_alloc: &'static str,
    pub col_percent: &'static str,
    pub col_files: &'static str,
    pub col_ext: &'static str,
    pub tab_map: &'static str,
    pub home_hint: &'static str,
    pub drives_title: &'static str,
    pub up: &'static str,
    pub empty_folder: &'static str,
    pub weightless: &'static str,
    pub share: &'static str,
    pub explorer: &'static str,
    pub more_items: &'static str,
    pub modified_on: &'static str,
    pub tab_ext: &'static str,
    pub open_in_files: &'static str,
    pub copy_path: &'static str,
    pub zoom_in: &'static str,
    pub small_items: &'static str,
    pub on_disk: &'static str,
    pub no_ext: &'static str,
    pub categories: [&'static str; Category::COUNT],
    pub units: [&'static str; 5],
    pub minimize: &'static str,
    pub maximize: &'static str,
    pub restore: &'static str,
    pub close: &'static str,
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

pub const EN: Strings = Strings {
    tagline: "See what fills your disk.",
    pick_folder: "Pick a folder",
    pick_folder_hint: "Scan any folder, share or USB stick",
    free_of: "{free} free of {total}",
    engine_fast: "Fast scan",
    engine_walk: "Standard scan",
    why_fast: "fatshame reads the NTFS file table directly: a whole drive in seconds.",
    why_walk_admin: "fatshame walks every folder. Run it as administrator to read the NTFS file table directly, many times faster.",
    why_walk_fs: "This file system has no NTFS file table, so fatshame walks every folder.",
    why_walk_os: "fatshame walks every folder with all your CPU cores. The table-reading fast scan exists for NTFS drives on Windows.",
    admin_hint: os(
        "Running as administrator makes drive scans much faster.",
        "macOS hides some folders from apps. Allow Full Disk Access in System Settings, then reopen fatshame.",
        "",
    ),
    restart_admin: os("Restart as administrator", "Allow Full Disk Access", ""),
    no_drives: "No drive found. Pick a folder instead.",
    scanning: "Scanning",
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
    scanned_in: "Scanned in {time}",
    denied: "{n} folders locked",
    denied_hint: os(
        "These folders could not be read, so their size is a lower bound. Run as administrator to read them.",
        "These folders could not be read, so their size is a lower bound. Allow Full Disk Access in System Settings to read them.",
        "These folders could not be read, so their size is a lower bound. Your user has no right to read them.",
    ),
    col_alloc: "On disk",
    col_percent: "%",
    col_files: "Files",
    col_ext: "Type",
    tab_map: "Bubbles",
    home_hint: "Click a drive to scan it.",
    drives_title: "Drives",
    up: "Up a level",
    empty_folder: "This folder is empty.",
    weightless: "Nothing here takes any space.",
    share: "{p} of {name}",
    explorer: "Explorer",
    more_items: "{n} more items",
    modified_on: "Modified {d}",
    tab_ext: "Types",
    open_in_files: os("Show in Explorer", "Show in Finder", "Show in file manager"),
    copy_path: "Copy path",
    zoom_in: "Zoom in",
    small_items: "{n} small items",
    on_disk: "on disk",
    no_ext: "(none)",
    categories: [
        "Video", "Images", "Audio", "Archives", "Code", "Programs", "Documents", "System", "Other",
    ],
    units: ["B", "KB", "MB", "GB", "TB"],
    minimize: "Minimize",
    maximize: "Maximize",
    restore: "Restore",
    close: "Close",
};

pub const FR: Strings = Strings {
    tagline: "Vois ce qui remplit ton disque.",
    pick_folder: "Choisir un dossier",
    pick_folder_hint: "Analyse un dossier, un partage ou une clé USB",
    free_of: "{free} libres sur {total}",
    engine_fast: "Analyse rapide",
    engine_walk: "Analyse standard",
    why_fast: "fatshame lit directement la table des fichiers NTFS : un disque entier en quelques secondes.",
    why_walk_admin: "fatshame parcourt chaque dossier. Lance-le en administrateur pour lire directement la table NTFS, bien plus vite.",
    why_walk_fs: "Ce système de fichiers n'a pas de table NTFS, fatshame parcourt donc chaque dossier.",
    why_walk_os: "fatshame parcourt chaque dossier sur tous tes cœurs. L'analyse rapide par la table existe pour les disques NTFS sous Windows.",
    admin_hint: os(
        "En administrateur, l'analyse d'un disque est bien plus rapide.",
        "macOS cache certains dossiers aux apps. Autorise l'accès complet au disque dans Réglages, puis rouvre fatshame.",
        "",
    ),
    restart_admin: os("Relancer en administrateur", "Autoriser l'accès complet", ""),
    no_drives: "Aucun disque trouvé. Choisis plutôt un dossier.",
    scanning: "Analyse",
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
    scanned_in: "Analysé en {time}",
    denied: "{n} dossiers verrouillés",
    denied_hint: os(
        "Ces dossiers n'ont pas pu être lus, leur taille est donc un minimum. Lance en administrateur pour les lire.",
        "Ces dossiers n'ont pas pu être lus, leur taille est donc un minimum. Autorise l'accès complet au disque dans Réglages pour les lire.",
        "Ces dossiers n'ont pas pu être lus, leur taille est donc un minimum. Ton utilisateur n'a pas le droit de les lire.",
    ),
    col_alloc: "Sur disque",
    col_percent: "%",
    col_files: "Fichiers",
    col_ext: "Type",
    tab_map: "Bulles",
    home_hint: "Clique sur un disque pour l'analyser.",
    drives_title: "Disques",
    up: "Dossier parent",
    empty_folder: "Ce dossier est vide.",
    weightless: "Rien ici ne prend de place.",
    share: "{p} de {name}",
    explorer: "Explorateur",
    more_items: "{n} autres éléments",
    modified_on: "Modifié le {d}",
    tab_ext: "Types",
    open_in_files: os("Afficher dans l'Explorateur", "Afficher dans le Finder", "Afficher dans le gestionnaire de fichiers"),
    copy_path: "Copier le chemin",
    zoom_in: "Zoomer",
    small_items: "{n} petits éléments",
    on_disk: "sur disque",
    no_ext: "(aucune)",
    categories: [
        "Vidéo", "Images", "Audio", "Archives", "Code", "Programmes", "Documents", "Système", "Autres",
    ],
    units: ["o", "Ko", "Mo", "Go", "To"],
    minimize: "Réduire",
    maximize: "Agrandir",
    restore: "Restaurer",
    close: "Fermer",
};

static CURRENT: OnceLock<&'static Strings> = OnceLock::new();

/// Picks the language once: `forced` ("en", "fr") or the OS locale.
pub fn init(forced: Option<&str>) {
    let lang = forced.map(str::to_owned).or_else(sys_locale::get_locale).unwrap_or_default();
    let strings = if lang.to_ascii_lowercase().starts_with("fr") { &FR } else { &EN };
    let _ = CURRENT.set(strings);
}

pub fn t() -> &'static Strings {
    CURRENT.get().copied().unwrap_or(&EN)
}

pub fn is_french() -> bool {
    std::ptr::eq(t(), &FR)
}

/// "1 file", "3 files"; French keeps the singular for 0 and 1.
pub fn files(n: u64) -> String {
    let one = if is_french() { n <= 1 } else { n == 1 };
    let word = if one { t().file_one.to_owned() } else { t().files.to_lowercase() };
    format!("{} {word}", crate::fmt::count(n))
}

pub fn folders(n: u64) -> String {
    let one = if is_french() { n <= 1 } else { n == 1 };
    let word = if one { t().folder_one.to_owned() } else { t().folders.to_lowercase() };
    format!("{} {word}", crate::fmt::count(n))
}
