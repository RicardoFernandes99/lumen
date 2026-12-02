use std::path::PathBuf;

fn main() {
    let cfg = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());

    // Android: its own screens, and libmpv from android/libs/<abi> (packaged into the APK by cargo-apk)
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        slint_build::compile_with_config("ui/android.slint", cfg).expect("failed to compile Slint UI");
        let abi = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
            Ok("aarch64") => "arm64-v8a",
            Ok("x86_64") => "x86_64",
            Ok("arm") => "armeabi-v7a",
            _ => "x86",
        };
        let libs = manifest.join("android").join("libs").join(abi);
        if !libs.join("libmpv.so").exists() {
            println!("cargo:warning=android/libs/{abi}/libmpv.so missing: run tools/fetch_libmpv_android.ps1");
        }
        println!("cargo:rustc-link-search=native={}", libs.display());
        println!("cargo:rustc-link-lib=dylib=mpv");
        println!("cargo:rerun-if-changed=ui/android.slint");
        return;
    }
    slint_build::compile_with_config("ui/app.slint", cfg).expect("failed to compile Slint UI");

    // Link against libmpv (import library generated into vendor/mpv).
    let mpv_dir = manifest.join("vendor").join("mpv");
    println!("cargo:rustc-link-search=native={}", mpv_dir.display());
    println!("cargo:rustc-link-lib=dylib=mpv");
    println!("cargo:rerun-if-changed=vendor/mpv/libmpv.dll.a");
    println!("cargo:rerun-if-changed=vendor/mpv/libmpv-2.dll");

    // Windows resources: app icon + version info (compiled with MSYS2 windres, linked as an object).
    println!("cargo:rerun-if-changed=assets/lumen.rc");
    println!("cargo:rerun-if-changed=assets/lumen.ico");
    {
        let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("lumen-res.o");
        let windres = [r"C:\msys64\ucrt64\bin\windres.exe", "windres"]
            .into_iter()
            .find(|w| std::process::Command::new(w).arg("--version").output().is_ok());
        if let Some(w) = windres {
            // windres runs gcc's preprocessor, which must be on PATH
            let path = format!(r"C:\msys64\ucrt64\bin;{}", std::env::var("PATH").unwrap_or_default());
            let ok = std::process::Command::new(w)
                .env("PATH", path)
                .current_dir(manifest.join("assets"))
                .args(["lumen.rc", "-O", "coff", "-o"])
                .arg(&out)
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if ok {
                println!("cargo:rustc-link-arg-bins={}", out.display());
            } else {
                println!("cargo:warning=windres failed: exe will have no icon");
            }
        } else {
            println!("cargo:warning=windres not found: exe will have no icon");
        }
    }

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
