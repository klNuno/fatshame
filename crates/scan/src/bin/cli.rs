//! `fatshame-cli <path> [--engine auto|ntfs|mft|walk] [--threads N] [--top N] [--at SUB] [--json]`:
//! scans, prints the time, the totals and the biggest children of the root;
//! `--at SUB` lists the children of that folder of the tree instead of the
//! root's (`Windows/System32`, matched by name); `--json` prints one JSON
//! object of totals instead, for benchmarks.

use std::path::PathBuf;

use fatshame_scan::{peak_memory_bytes, scan, Engine, Progress, ScanOptions};

const USAGE: &str = "usage: fatshame-cli <path> [--engine auto|ntfs|mft|walk] [--threads N] [--top N] [--at SUB] [--json]";

fn main() {
    let mut args = std::env::args().skip(1);
    let mut root = None;
    let mut options = ScanOptions::default();
    let mut top = 20;
    let mut json = false;
    let mut at = String::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--engine" => {
                options.engine = match args.next().as_deref() {
                    Some("ntfs") => Engine::Ntfs,
                    Some("walk") => Engine::Walk,
                    Some("mft") => Engine::Mft,
                    _ => Engine::Auto,
                }
            }
            "--threads" => options.threads = args.next().and_then(|n| n.parse().ok()).unwrap_or(0),
            "--top" => top = args.next().and_then(|n| n.parse().ok()).unwrap_or(top),
            "--json" => json = true,
            "--at" => at = args.next().unwrap_or_default(),
            "-h" | "--help" => {
                println!("{USAGE}");
                return;
            }
            _ => root = Some(PathBuf::from(arg)),
        }
    }
    let Some(root) = root else {
        eprintln!("{USAGE}");
        std::process::exit(2);
    };
    let result = match scan(&root, &options, &Progress::default()) {
        Ok(result) => result,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let tree = &result.tree;
    let total = tree.node(tree.root());
    if json {
        let engine = match result.engine {
            Engine::Ntfs => "ntfs",
            Engine::Mft => "mft",
            _ => "walk",
        };
        println!(
            "{{\"engine\":\"{engine}\",\"ms\":{},\"nodes\":{},\"files\":{},\"dirs\":{},\"size\":{},\"alloc\":{},\"denied\":{},\"heap_bytes\":{},\"peak_memory_bytes\":{}}}",
            result.elapsed.as_millis(),
            tree.len(),
            total.files,
            total.dirs,
            total.size,
            total.alloc,
            result.denied,
            tree.heap_bytes(),
            peak_memory_bytes()
        );
        return;
    }
    println!(
        "engine={:?} ms={} nodes={} files={} dirs={} size={} alloc={} denied={} heap_mib={:.1}",
        result.engine,
        result.elapsed.as_millis(),
        tree.len(),
        total.files,
        total.dirs,
        total.size,
        total.alloc,
        result.denied,
        tree.heap_bytes() as f64 / 1048576.0
    );
    let mut shown = tree.root();
    for part in at.split(['/', '\\']).filter(|p| !p.is_empty()) {
        let Some(&kid) = tree.children(shown).iter().find(|&&k| tree.name(k).eq_ignore_ascii_case(part)) else {
            eprintln!("{part}: not found under {}", tree.path(shown).display());
            std::process::exit(1);
        };
        shown = kid;
    }
    if shown != tree.root() {
        let node = tree.node(shown);
        println!("at={} files={} dirs={} size={} alloc={}", tree.path(shown).display(), node.files, node.dirs, node.size, node.alloc);
    }
    for &kid in tree.children(shown).iter().take(top) {
        let node = tree.node(kid);
        println!("{:>16} {:>16} {}", node.alloc, node.size, tree.name(kid));
    }
}
