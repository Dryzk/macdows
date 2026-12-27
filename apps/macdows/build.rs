fn release() -> (String, u16) {
    // Both platforms package the same release. Check the plist even on
    // Windows so a forgotten bundle update fails before either build ships.
    println!("cargo:rerun-if-changed=../../packaging/Info.plist");
    let plist = std::fs::read_to_string("../../packaging/Info.plist").unwrap();
    let value = |key: &str| {
        plist
            .split_once(&format!("<key>{key}</key>"))
            .unwrap()
            .1
            .trim_start()
            .strip_prefix("<string>")
            .unwrap()
            .split_once("</string>")
            .unwrap()
            .0
    };
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    assert_eq!(
        version,
        value("CFBundleShortVersionString"),
        "Mac and Windows versions must match"
    );
    let build = value("CFBundleVersion")
        .parse::<u16>()
        .expect("numeric Macdows build");
    println!("cargo:rustc-env=MACDOWS_BUILD={build}");
    (version, build)
}

fn main() {
    let (version, build) = release();
    println!("cargo:rerun-if-changed=examples/desktop/editor.m");
    println!("cargo:rerun-if-changed=src/native.h");
    #[cfg(windows)]
    native_windows();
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
            let numeric = version.replace('.', ",");
            let script = format!(
                r#"1 ICON "../../packaging/macdows.ico"
1 VERSIONINFO
FILEVERSION {numeric},{build}
PRODUCTVERSION {numeric},{build}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0
FILEOS 0x40004L
FILETYPE 1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "Macdows\0"
            VALUE "ProductName", "Macdows\0"
            VALUE "FileVersion", "{version}.{build}\0"
            VALUE "ProductVersion", "{version}\0"
            VALUE "OriginalFilename", "Macdows.exe\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
            );
            std::fs::write(&file, script).unwrap();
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
    println!("cargo:rerun-if-changed=src/apple_text.h");
    println!("cargo:rerun-if-changed=src/apple_ax.h");
    println!("cargo:rerun-if-changed=src/apple_menu.h");
    println!("cargo:rerun-if-changed=src/apple_detail.h");
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap() != "macos" {
        return;
    }
    let out = std::env::var("OUT_DIR").unwrap();
    let lib = format!("{out}/libmacdows_apple.a");
    let mut objs = vec![];
    for name in [
        "apple",
        "apple_camera",
        "apple_desktop",
        "apple_recovery",
        "apple_surface",
        "apple_display",
        "apple_check",
    ] {
        let src = format!("src/{name}.m");
        let obj = format!("{out}/{name}.o");
        println!("cargo:rerun-if-changed={src}");
        assert!(
            std::process::Command::new("clang")
                .args(std::env::var_os("CARGO_FEATURE_DESKTOP_TEST").map(|_| "-DMD_DESKTOP_TEST"))
                .args([
                    "-mmacosx-version-min=14.0",
                    "-fobjc-arc",
                    "-Wall",
                    "-O2",
                    "-c",
                    &src,
                    "-o",
                    &obj
                ])
                .status()
                .unwrap()
                .success()
        );
        objs.push(obj);
    }
    assert!(
        std::process::Command::new("ar")
            .args(["rcs", &lib])
            .args(objs)
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib=static=macdows_apple");
    for framework in [
        "AppKit",
        "CoreText",
        "CoreGraphics",
        "CoreImage",
        "ApplicationServices",
        "ScreenCaptureKit",
        "CoreMedia",
        "CoreVideo",
        "QuartzCore",
        "Carbon",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}

#[cfg(windows)]
fn native_windows() {
    println!("cargo:rerun-if-changed=src/windows_controls.hpp");
    println!("cargo:rerun-if-changed=src/windows_display.hpp");
    println!("cargo:rerun-if-changed=src/windows_pointer.hpp");
    println!("cargo:rerun-if-changed=src/windows_edit.hpp");
    println!("cargo:rerun-if-changed=src/windows_wheel.hpp");
    println!("cargo:rerun-if-changed=src/windows_owned.hpp");
    for (file, lib) in [
        ("capture", "capture"),
        ("windows", "desktop"),
        ("surface", "surface"),
        ("windows_display", "extension"),
    ] {
        let src = format!("src/{file}.cpp");
        println!("cargo:rerun-if-changed={src}");

        let mut build = cc::Build::new();
        if std::env::var_os("CARGO_FEATURE_DESKTOP_TEST").is_some() {
            build.define("MD_DESKTOP_TEST", None);
        }
        build
            .cpp(true)
            .file(src)
            .flag("/std:c++20")
            .flag("/utf-8")
            .flag("/EHsc")
            .define("UNICODE", None)
            .define("_UNICODE", None)
            .define("NOMINMAX", None)
            .compile(lib);
    }
    for lib in [
        "windowsapp",
        "d3d11",
        "dxgi",
        "d2d1",
        "dwmapi",
        "winmm",
        "user32",
        "imm32",
        "gdi32",
        "ole32",
        "oleacc",
        "cfgmgr32",
        "shell32",
    ] {
        println!("cargo:rustc-link-lib={lib}");
    }
}
