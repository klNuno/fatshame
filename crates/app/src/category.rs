//! File categories for the colours of the map, from the extension.

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

use fatshame_scan::{NONE, NodeId, Tree, flags};

use crate::subtree;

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
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "flv" | "mpg" | "mpeg"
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
            | "js" | "mjs" | "cjs" | "ts" | "mts" | "cts" | "tsx" | "jsx" | "go" | "rb" | "php" | "swift" | "lua"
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

/// The extension of a file name, lowercased in `buf`; "" for none.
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

/// Bytes per category.
pub type Totals = [u64; Category::COUNT];

/// The category of a file.
pub fn of_file(tree: &Tree, id: NodeId, buf: &mut String) -> Category {
    if tree.node(id).flags & flags::SYNTHETIC != 0 {
        return Category::System;
    }
    let name = tree.name(id);
    // Versioned shared libraries: libfoo.so.1.2
    if name.contains(".so.") {
        return Category::Executable;
    }
    match ext_of(name, buf) {
        // What Windows keeps its memory in, under a driver's extension.
        "sys" if ["pagefile.sys", "hiberfil.sys", "swapfile.sys"].iter().any(|s| name.eq_ignore_ascii_case(s)) => Category::System,
        ext => Category::of_ext(ext),
    }
}

fn biggest(totals: &Totals) -> u8 {
    (0..Category::COUNT).max_by_key(|&i| totals[i]).unwrap_or(Category::Other as usize) as u8
}

/// Sums the subtree of `root`, a folder's own bytes (NTFS index clusters) as
/// System, and tells `folder` the biggest category of every folder in it.
fn sum(tree: &Tree, root: NodeId, stop: &(dyn Fn() -> bool + Sync), cat: impl Fn(NodeId) -> u8 + Sync, folder: impl Fn(NodeId, u8) + Sync) -> Option<Totals> {
    struct Frame {
        id: NodeId,
        next: usize,
        acc: Totals,
    }
    let weight = Weight::of(tree);
    let close = |id: NodeId, mut acc: Totals| {
        acc[Category::System as usize] += weight.get(tree, id).saturating_sub(acc.iter().sum());
        folder(id, biggest(&acc));
        acc
    };
    let add = |to: &mut Totals, from: &Totals| (0..Category::COUNT).for_each(|i| to[i] += from[i]);
    let pieces = subtree::pieces(tree, root);
    let sums = subtree::spread(pieces.runs.len(), stop, &|i| {
        let mut acc: Totals = Default::default();
        let mut stack: Vec<Frame> = Vec::new();
        for &top in pieces.runs[i].1 {
            let mut at = Some(top);
            // Depth first; a folder adds up once all it holds has.
            while let Some(id) = at {
                if tree.node(id).is_dir() {
                    stack.push(Frame { id, next: 0, acc: Default::default() });
                } else {
                    stack.last_mut().map_or(&mut acc, |f| &mut f.acc)[cat(id) as usize] += weight.get(tree, id);
                }
                at = loop {
                    let Some(f) = stack.last_mut() else { break None };
                    if let Some(&kid) = tree.children(f.id).get(f.next) {
                        f.next += 1;
                        break Some(kid);
                    }
                    let f = stack.pop().expect("a frame is open");
                    let done = close(f.id, f.acc);
                    add(stack.last_mut().map_or(&mut acc, |f| &mut f.acc), &done);
                };
            }
        }
        acc
    })?;
    let mut cut: Vec<Totals> = vec![Default::default(); pieces.cut.len()];
    for ((parent, _), s) in pieces.runs.iter().zip(&sums) {
        add(&mut cut[*parent], s);
    }
    // Inner folders come after the ones they were cut from.
    for (i, &(id, parent)) in pieces.cut.iter().enumerate().rev() {
        cut[i] = close(id, cut[i]);
        if let Some(parent) = parent {
            let done = cut[i];
            add(&mut cut[parent], &done);
        }
    }
    Some(cut[0])
}

/// One category per node: a file's own, a folder's biggest by weight. `None`
/// once `stop` said so.
pub fn categorize(tree: &Tree, stop: &(dyn Fn() -> bool + Sync)) -> Option<Vec<u8>> {
    const RUN: usize = 1 << 15;
    let n = tree.len();
    let files = subtree::spread(n.div_ceil(RUN), stop, &|i| {
        let mut buf = String::new();
        (i * RUN..((i + 1) * RUN).min(n))
            .map(|id| {
                let id = id as NodeId;
                AtomicU8::new(if tree.node(id).is_dir() { Category::Other } else { of_file(tree, id, &mut buf) } as u8)
            })
            .collect::<Vec<_>>()
    })?;
    let cats: Vec<AtomicU8> = files.into_iter().flatten().collect();
    sum(tree, tree.root(), stop, |id| cats[id as usize].load(Relaxed), |id, cat| cats[id as usize].store(cat, Relaxed))?;
    Some(cats.into_iter().map(AtomicU8::into_inner).collect())
}

/// Per category under `root`, by `Weight`, so the strip adds up to the map.
pub fn totals(tree: &Tree, cats: &[u8], root: NodeId, stop: &(dyn Fn() -> bool + Sync)) -> Option<Totals> {
    sum(tree, root, stop, |id| cats[id as usize], |_, _| {})
}

/// The biggest category of the folders above a node taken out, again: for
/// the small ones, which the map may show as one colour.
pub fn refresh(tree: &Tree, cats: &mut [u8], from: NodeId) {
    let mut at = from;
    while at != NONE && tree.node(at).files < 50_000 {
        if let Some(totals) = totals(tree, cats, at, &|| false) {
            cats[at as usize] = biggest(&totals);
        }
        at = tree.node(at).parent;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fatshame_scan::Entry;

    fn categorize(t: &Tree) -> Vec<u8> {
        super::categorize(t, &|| false).unwrap()
    }

    fn totals(t: &Tree, cats: &[u8], root: NodeId) -> Totals {
        super::totals(t, cats, root, &|| false).unwrap()
    }

    /// The same sums the plain way: every folder's subtree, children first.
    fn plain(tree: &Tree) -> (Vec<u8>, Vec<Totals>) {
        let weight = Weight::of(tree);
        let mut order = vec![tree.root()];
        let mut i = 0;
        while i < order.len() {
            order.extend_from_slice(tree.children(order[i]));
            i += 1;
        }
        let mut cats = vec![Category::Other as u8; tree.len()];
        let mut sums: Vec<Totals> = vec![Default::default(); tree.len()];
        let mut buf = String::new();
        for &id in order.iter().rev() {
            let mut acc = sums[id as usize];
            if tree.node(id).is_dir() {
                acc[Category::System as usize] += weight.get(tree, id) - acc.iter().sum::<u64>();
                cats[id as usize] = biggest(&acc);
            } else {
                cats[id as usize] = of_file(tree, id, &mut buf) as u8;
                acc[cats[id as usize] as usize] += weight.get(tree, id);
            }
            sums[id as usize] = acc;
            if tree.node(id).parent != NONE {
                let up = &mut sums[tree.node(id).parent as usize];
                (0..Category::COUNT).for_each(|c| up[c] += acc[c]);
            }
        }
        (cats, sums)
    }

    #[test]
    fn threads_find_what_a_plain_walk_does() {
        let t = subtree::tests::sample();
        let (want, sums) = plain(&t);
        let cats = categorize(&t);
        let mut stack = vec![t.root()];
        while let Some(id) = stack.pop() {
            assert_eq!(cats[id as usize], want[id as usize], "category of {}", t.name(id));
            stack.extend_from_slice(t.children(id));
        }
        for root in [0, t.children(0)[0], t.children(0)[1], t.children(0)[2]] {
            assert_eq!(totals(&t, &cats, root), sums[root as usize], "totals of {}", t.name(root));
        }
        assert!(super::categorize(&t, &|| true).is_none(), "called off");
    }

    #[test]
    fn windows_memory_files_and_typescript_get_their_own_kind() {
        let mut t = Tree::new("/r");
        let mut file = |name: &str| t.push(0, name, Entry { size: 1, alloc: 1, ..Default::default() });
        let (page, hiber, driver) = (file("pagefile.sys"), file("Hiberfil.sys"), file("nvlddmkm.sys"));
        let (ts, camera) = (file("main.ts"), file("clip.m2ts"));
        t.finish();
        let cats = categorize(&t);
        let cat = |id: NodeId| cats[id as usize];
        assert_eq!((cat(page), cat(hiber)), (Category::System as u8, Category::System as u8));
        assert_eq!(cat(driver), Category::Executable as u8);
        assert_eq!((cat(ts), cat(camera)), (Category::Code as u8, Category::Video as u8));
    }

    #[test]
    fn a_folder_changes_kind_with_what_leaves_it() {
        let mut t = Tree::new("/r");
        let d = t.push(0, "d", Entry { flags: flags::DIR, ..Default::default() });
        let v = t.push(d, "a.mkv", Entry { size: 900, alloc: 900, ..Default::default() });
        t.push(d, "b.rs", Entry { size: 100, alloc: 100, ..Default::default() });
        t.finish();
        let mut cats = categorize(&t);
        assert_eq!(cats[d as usize], Category::Video as u8);
        assert!(t.remove(v));
        refresh(&t, &mut cats, d);
        assert_eq!((cats[d as usize], cats[0]), (Category::Code as u8, Category::Code as u8));
    }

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
