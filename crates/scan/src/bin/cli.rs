//! `fatshame-cli <path> [--engine auto|ntfs|walk] [--top N]`: scans, prints
//! the time, the totals and the biggest children of the root.

use std::path::PathBuf;

use fatshame_scan::{scan, Engine, Progress, ScanOptions};

fn main() {
    let mut args = std::env::args().skip(1);
    let mut root = None;
    let mut options = ScanOptions::default();
    let mut top = 20;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--engine" => {
                options.engine = match args.next().as_deref() {
                    Some("ntfs") => Engine::Ntfs,
                    Some("walk") => Engine::Walk,
                    _ => Engine::Auto,
                }
            }
            "--top" => top = args.next().and_then(|n| n.parse().ok()).unwrap_or(top),
            _ => root = Some(PathBuf::from(arg)),
        }
    }
    let Some(root) = root else {
        eprintln!("usage: fatshame-cli <path> [--engine auto|ntfs|walk] [--top N]");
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
    for &kid in tree.children(tree.root()).iter().take(top) {
        let node = tree.node(kid);
        println!("{:>16} {:>16} {}", node.alloc, node.size, tree.name(kid));
    }
}
