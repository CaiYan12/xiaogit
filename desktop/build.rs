//! Build script: reads `desktop/version.json` (the single version source),
//! exposes it to the binary via `cargo:rustc-env`, and generates the Windows
//! version resource + icon.

#[path = "src/version.rs"]
mod version;

use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=version.json");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=icon.ico");
    println!("cargo:rerun-if-changed=icon-32.rgba");

    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set by cargo");
    let raw = std::fs::read_to_string(Path::new(&manifest_dir).join("version.json"))
        .expect("read desktop/version.json");
    let json: serde_json::Value = serde_json::from_str(&raw).expect("parse desktop/version.json");
    let upstream = json["upstream"]
        .as_str()
        .expect("version.json: \"upstream\" must be a string")
        .to_string();
    let revision = u32::try_from(
        json["revision"]
            .as_u64()
            .expect("version.json: \"revision\" must be a non-negative integer"),
    )
    .expect("version.json: \"revision\" must fit in 32 bits");

    let file = version::file_version(&upstream, revision);
    let file_string = format!("{}.{}.{}.{}", file[0], file[1], file[2], file[3]);

    println!("cargo:rustc-env=XIAOGIT_UPSTREAM_VERSION={upstream}");
    println!("cargo:rustc-env=XIAOGIT_REVISION={revision}");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("icon.ico");
        res.set("FileDescription", "小Git书");
        res.set("ProductName", "小Git书");
        res.set("OriginalFilename", "xiaogit-desktop.exe");
        res.set("FileVersion", &file_string);
        res.set("ProductVersion", &file_string);
        let packed = ((file[0] as u64) << 48)
            | ((file[1] as u64) << 32)
            | ((file[2] as u64) << 16)
            | file[3] as u64;
        res.set_version_info(winresource::VersionInfo::FILEVERSION, packed);
        res.set_version_info(winresource::VersionInfo::PRODUCTVERSION, packed);
        res.compile().expect("compile Windows version resource");
    }
}
