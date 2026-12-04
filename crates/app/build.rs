//! Embeds the icon in the Windows exe (rc.exe with MSVC, windres with GNU,
//! the cross `x86_64-w64-mingw32-windres` from Linux). No-op elsewhere.

fn main() {
    println!("cargo:rerun-if-changed=fatshame.rc");
    println!("cargo:rerun-if-changed=assets/fatshame.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("fatshame.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("the icon resource did not compile");
    }
}
