fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap() == "windows" {
        println!("cargo:rerun-if-changed=../../packaging/macdows.ico");
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let kit =
            std::path::PathBuf::from(std::env::var_os("ProgramFiles(x86)").unwrap_or_default())
                .join("Windows Kits/10/bin");
        let rc = std::fs::read_dir(kit)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path().join("x64/rc.exe"))
            .filter(|p| p.is_file())
            .max();
        if let Some(rc) = rc {
            let file = out.join("app.rc");
            let res = out.join("app.res");
            std::fs::write(&file, "1 ICON \"../../packaging/macdows.ico\"\n").unwrap();
            assert!(
                std::process::Command::new(rc)
                    .args(["/nologo", "/fo"])
                    .arg(&res)
                    .arg(&file)
                    .status()
                    .unwrap()
                    .success()
            );
            println!("cargo:rustc-link-arg={}", res.display());
        }
    }
    println!("cargo:rerun-if-changed=src/apple.m");
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap() != "macos" {
        return;
    }
    let out = std::env::var("OUT_DIR").unwrap();
    let obj = format!("{out}/apple.o");
    let lib = format!("{out}/libmacdows_apple.a");
    assert!(
        std::process::Command::new("clang")
            .args([
                "-mmacosx-version-min=14.0",
                "-fobjc-arc",
                "-O2",
                "-c",
                "src/apple.m",
                "-o",
                &obj
            ])
            .status()
            .unwrap()
            .success()
    );
    assert!(
        std::process::Command::new("ar")
            .args(["rcs", &lib, &obj])
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib=static=macdows_apple");
    for framework in [
        "AppKit",
        "CoreGraphics",
        "ApplicationServices",
        "ScreenCaptureKit",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}
