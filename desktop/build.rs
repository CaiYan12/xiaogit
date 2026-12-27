//! Build script: reads `desktop/version.json` (the single version source),
//! exposes it to the binary via `cargo:rustc-env`, stages the embedded frontend
//! assets (lucide script + license) in `OUT_DIR`, and generates the Windows
//! version resource + icon.

#[path = "src/lucide.rs"]
mod lucide;
#[path = "src/version.rs"]
mod version;

use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=version.json");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=icon.ico");
    println!("cargo:rerun-if-changed=icon-32.rgba");

    // 嵌入前端的源文件与 lucide 两处来源：任一变更都触发重编译。
    for path in [
        "../public",
        "../public/index.html",
        "../public/app.js",
        "../public/style.css",
        "../public/data.json",
        "../node_modules/lucide",
        "../node_modules/lucide/dist/umd",
        "../node_modules/lucide/dist/umd/lucide.min.js",
        "../node_modules/lucide/LICENSE",
        "vendor",
        "vendor/lucide.min.js",
        "vendor/LICENSE",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }

    let manifest_dir =
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set by cargo");
    let manifest_path = Path::new(&manifest_dir);
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));

    // 选中的 lucide 脚本与许可复制进 OUT_DIR，供 `include_bytes!` / `include_str!` 嵌入。
    let lucide_js = lucide::js(manifest_path);
    let lucide_license = lucide::license(manifest_path);
    copy_asset(&lucide_js, &out_dir.join("icons.js"));
    copy_asset(&lucide_license, &out_dir.join("lucide.LICENSE"));
    println!("cargo:rerun-if-changed={}", lucide_js.display());
    println!("cargo:rerun-if-changed={}", lucide_license.display());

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

fn copy_asset(from: &Path, to: &Path) {
    std::fs::copy(from, to)
        .unwrap_or_else(|err| panic!("copy {} -> {}: {err}", from.display(), to.display()));
}
