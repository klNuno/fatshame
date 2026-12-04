//! File categories for the treemap colours, from the extension.

use fatshame_scan::{flags, NodeId, Tree};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Category {
    Video,
    Image,
    Audio,
    Archive,
    Code,
    Executable,
    Document,
    System,
    Other,
}

impl Category {
    pub const COUNT: usize = 9;
    /// The category of a lowercase extension, without the dot.
    pub fn of_ext(ext: &str) -> Category {
        use Category::*;
        match ext {
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "flv" | "mpg" | "mpeg" | "ts"
            | "m2ts" | "vob" | "3gp" | "bik" | "bk2" | "usm" => Video,
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "svg" | "ico"
            | "heic" | "heif" | "avif" | "raw" | "cr2" | "nef" | "arw" | "dng" | "psd" | "xcf"
            | "dds" | "tga" | "exr" | "hdr" | "ktx" | "ktx2" | "xpm" | "icns" => Image,
            "mp3" | "wav" | "flac" | "ogg" | "opus" | "m4a" | "aac" | "wma" | "aiff" | "aif"
            | "mid" | "midi" | "wem" | "bnk" | "fsb" | "flp" => Audio,
            "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "lz4" | "lzma"
            | "cab" | "iso" | "img" | "dmg" | "vhd" | "vhdx" | "vmdk" | "qcow2" | "wim" | "esd"
            | "pak" | "vpk" | "deb" | "rpm" | "apk" | "jar" | "crate" | "whl" | "zstd" | "br"
            | "squashfs" | "snap" | "xpi" | "nupkg" => Archive,
            "rs" | "c" | "h" | "cc" | "cpp" | "hpp" | "cxx" | "cs" | "java" | "kt" | "py" | "pyc"
            | "js" | "mjs" | "cjs" | "tsx" | "jsx" | "go" | "rb" | "php" | "swift" | "lua"
            | "sh" | "ps1" | "bat" | "cmd" | "pl" | "pm" | "html" | "htm" | "css" | "scss" | "vue"
            | "svelte" | "json" | "toml" | "yaml" | "yml" | "xml" | "ini" | "cfg" | "conf"
            | "sql" | "gd" | "glsl" | "hlsl" | "wgsl" | "shader" | "cmake" | "mk" | "rlib"
            | "rmeta" | "d" | "o" | "obj" | "a" | "lib" | "pdb" | "class" | "map" | "el" | "elc"
            | "hs" | "ml" | "zig" | "dart" | "r" | "m" | "mm" | "asm" | "s" | "inc" | "pyi" => {
                Code
            }
            "exe" | "dll" | "so" | "dylib" | "msi" | "msix" | "appx" | "sys" | "drv" | "efi"
            | "com" | "scr" | "ocx" | "appimage" | "elf" | "bin" | "node" | "wasm" => Executable,
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp"
            | "rtf" | "txt" | "md" | "csv" | "epub" | "mobi" | "tex" | "pages" | "numbers"
            | "key" | "one" | "msg" | "eml" | "log" | "chm" | "rst" | "org"
            | "page" | "info" => Document,
            "" | "dat" | "db" | "sqlite" | "ldb" | "idx" | "cache" | "tmp" | "temp" | "bak"
            | "old" | "lock" | "etl" | "evtx" | "mui" | "cat" | "manifest" | "mum" | "pf"
            | "regtrans-ms" | "blf" | "edb" | "jrs" | "chk" | "hive" | "pri" | "nls" | "ttf"
            | "otf" | "ttc" | "woff" | "woff2" | "fon" | "pcf" | "mo" | "gmo" | "qm" | "hwdb"
            | "swp" | "journal" | "pack" | "sst" | "vdf" | "acf" | "sav" => System,
            _ => Other,
        }
    }
}

/// The extension of a file name, lowercased in `buf`, as `Tree::extensions` reads it.
pub fn ext_of<'a>(name: &str, buf: &'a mut String) -> &'a str {
    buf.clear();
    if let Some(dot) = name.rfind('.')
        && dot > 0
        && dot + 1 < name.len()
        && name.len() - dot <= 16
    {
        buf.push_str(&name[dot + 1..]);
        buf.make_ascii_lowercase();
    }
    buf.as_str()
}

/// What a node weighs on the map, in its legend and in its folder's colour:
/// bytes on disk, or bytes when the file system reports no allocation at all.
#[derive(Clone, Copy, Debug)]
pub struct Weight {
    alloc: bool,
}

impl Weight {
    pub fn of(tree: &Tree) -> Weight {
        Weight { alloc: tree.node(tree.root()).alloc > 0 }
    }

    pub fn get(self, tree: &Tree, id: NodeId) -> u64 {
        let n = tree.node(id);
        if self.alloc { n.alloc } else { n.size }
    }
}

/// One category per node: a file's own, a folder's biggest by bytes on disk.
/// Folders are summed in a depth-first walk, so memory stays in the depth.
pub fn categorize(tree: &Tree) -> Vec<u8> {
    let weight = Weight::of(tree);
    let mut cats = vec![Category::Other as u8; tree.len()];
    let mut buf = String::new();
    struct Frame {
        id: NodeId,
        next: usize,
        acc: [u64; Category::COUNT],
    }
    let mut stack = vec![Frame { id: tree.root(), next: 0, acc: [0; Category::COUNT] }];
    while let Some(top) = stack.last_mut() {
        let kids = tree.children(top.id);
        if let Some(&kid) = kids.get(top.next) {
            top.next += 1;
            let node = tree.node(kid);
            if node.is_dir() {
                stack.push(Frame { id: kid, next: 0, acc: [0; Category::COUNT] });
            } else {
                let cat = if node.flags & flags::SYNTHETIC != 0 {
                    Category::System
                } else {
                    let name = tree.name(kid);
                    // Versioned shared libraries: libfoo.so.1.2
                    if name.contains(".so.") {
                        Category::Executable
                    } else {
                        Category::of_ext(ext_of(name, &mut buf))
                    }
                };
                cats[kid as usize] = cat as u8;
                top.acc[cat as usize] += weight.get(tree, kid);
            }
            continue;
        }
        let mut done = stack.pop().expect("stack is not empty");
        // The folder's own bytes (NTFS index clusters) count as System.
        let own = weight.get(tree, done.id).saturating_sub(done.acc.iter().sum());
        done.acc[Category::System as usize] += own;
        let best = (0..Category::COUNT).max_by_key(|&i| done.acc[i]).unwrap_or(8);
        cats[done.id as usize] = best as u8;
        if let Some(parent) = stack.last_mut() {
            for i in 0..Category::COUNT {
                parent.acc[i] += done.acc[i];
            }
        }
    }
    cats
}

/// Per category under `root`, by `Weight`, folders' own bytes as System, so
/// the legend adds up to the map.
pub fn totals(tree: &Tree, cats: &[u8], root: NodeId) -> [u64; Category::COUNT] {
    let weight = Weight::of(tree);
    let mut acc = [0u64; Category::COUNT];
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        let node = tree.node(id);
        if node.is_dir() {
            let kids = tree.children(id);
            stack.extend_from_slice(kids);
            // The folder's own bytes, as `categorize` counts them.
            let held: u64 = kids.iter().map(|&k| weight.get(tree, k)).sum();
            acc[Category::System as usize] += weight.get(tree, id).saturating_sub(held);
        } else {
            acc[cats[id as usize] as usize] += weight.get(tree, id);
        }
    }
    acc
}

#[cfg(test)]
mod tests {
    use super::*;
    use fatshame_scan::{Entry, NONE};

    #[test]
    fn a_folder_takes_its_biggest_category() {
        let mut t = Tree::new("/r");
        let d = t.push(0, "d", Entry { flags: flags::DIR, ..Default::default() });
        let v = t.push(d, "a.MKV", Entry { size: 900, alloc: 900, ..Default::default() });
        let c = t.push(d, "b.rs", Entry { size: 100, alloc: 100, ..Default::default() });
        let _lost = t.push(NONE, "x.png", Entry { size: 1, alloc: 1, ..Default::default() });
        t.finish();
        let cats = categorize(&t);
        assert_eq!(cats[v as usize], Category::Video as u8);
        assert_eq!(cats[c as usize], Category::Code as u8);
        assert_eq!(cats[d as usize], Category::Video as u8);
        assert_eq!(totals(&t, &cats, 0)[Category::Code as usize], 100);
    }

    /// A file with bytes but none on disk (sparse, cloud placeholder) next
    /// to one with bytes on disk, on a file system that reports allocation.
    fn sparse_video() -> (Tree, NodeId, NodeId) {
        let mut t = Tree::new("/r");
        let d = t.push(0, "d", Entry { flags: flags::DIR, ..Default::default() });
        let _v = t.push(d, "big.mp4", Entry { size: 16 << 20, alloc: 0, ..Default::default() });
        let c = t.push(d, "a.rs", Entry { size: 100, alloc: 4096, ..Default::default() });
        t.finish();
        (t, d, c)
    }

    #[test]
    fn a_folder_own_bytes_count_in_the_legend() {
        // An NTFS folder holds index clusters of its own.
        let mut t = Tree::new("/r");
        let d = t.push(0, "d", Entry { flags: flags::DIR, alloc: 8192, ..Default::default() });
        let _f = t.push(d, "a.rs", Entry { size: 100, alloc: 4096, ..Default::default() });
        t.finish();
        assert_eq!(t.node(0).alloc, 12288);
        let cats = categorize(&t);
        let legend = totals(&t, &cats, 0);
        assert_eq!(legend.iter().sum::<u64>(), 12288, "legend total differs from the map's");
        assert_eq!(totals(&t, &cats, d).iter().sum::<u64>(), 12288, "zoomed legend differs");
    }

    #[test]
    fn the_legend_weighs_like_the_map() {
        let (t, _, _) = sparse_video();
        let cats = categorize(&t);
        let legend = totals(&t, &cats, 0);
        assert_eq!(legend[Category::Video as usize], 0, "0 bytes on disk shown in the legend");
        assert_eq!(legend.iter().sum::<u64>(), t.node(0).alloc, "legend total differs from the map's");
    }

    #[test]
    fn a_folder_category_weighs_like_the_map() {
        let (t, d, c) = sparse_video();
        let cats = categorize(&t);
        assert_eq!(cats[d as usize], cats[c as usize], "folder coloured by bytes it does not hold on disk");
    }
}
