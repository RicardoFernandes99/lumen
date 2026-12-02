use std::path::PathBuf;

fn main() {
    let cfg = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config("ui/app.slint", cfg).expect("failed to compile Slint UI");

    // Link against libmpv (import library generated into vendor/mpv).
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let mpv_dir = manifest.join("vendor").join("mpv");
    println!("cargo:rustc-link-search=native={}", mpv_dir.display());
    println!("cargo:rustc-link-lib=dylib=mpv");
    println!("cargo:rerun-if-changed=vendor/mpv/libmpv.dll.a");
    println!("cargo:rerun-if-changed=vendor/mpv/libmpv-2.dll");

    // Copy the DLL next to the built executable so `cargo run` just works.
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    // OUT_DIR = target/<profile>/build/<pkg>[/<hash>]/out  -> target/<profile>
    let profile_dir = out_dir
        .ancestors()
        .find(|p| p.file_name().map(|n| n == "build").unwrap_or(false))
        .and_then(|p| p.parent());
    if let Some(profile_dir) = profile_dir {
        let src = mpv_dir.join("libmpv-2.dll");
        // next to the app, and next to test binaries (target/<profile>/deps)
        for dst in [profile_dir.join("libmpv-2.dll"), profile_dir.join("deps").join("libmpv-2.dll")] {
            // copy when missing or different (so swapping vendor/mpv/libmpv-2.dll takes effect)
            let len = |p: &PathBuf| std::fs::metadata(p).map(|m| m.len()).ok();
            if src.exists() && len(&src) != len(&dst) {
                let _ = std::fs::create_dir_all(dst.parent().unwrap());
                let _ = std::fs::copy(&src, &dst);
            }
        }
    }
}
