//! lucide 资源定位规则：node_modules 安装副本优先，缺失时回退工程内 vendor 副本。

#[allow(dead_code)]
#[path = "../src/lucide.rs"]
mod lucide;

use std::path::{Path, PathBuf};

const INSTALLED_JS: &str = "../node_modules/lucide/dist/umd/lucide.min.js";
const INSTALLED_LICENSE: &str = "../node_modules/lucide/LICENSE";
const VENDOR_JS: &str = "vendor/lucide.min.js";
const VENDOR_LICENSE: &str = "vendor/LICENSE";

/// 在临时目录下模拟 `repo/desktop` 布局，返回其中的 `desktop` 目录作为 manifest_dir。
fn temp_dir(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "xiaogit-lucide-test-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let desktop = root.join("desktop");
    std::fs::create_dir_all(&desktop).unwrap();
    desktop
}

fn cleanup(manifest_dir: &Path) {
    let _ = std::fs::remove_dir_all(manifest_dir.parent().unwrap());
}

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

#[test]
fn prefers_installed_node_modules_copy() {
    let dir = temp_dir("installed");
    write(&dir.join(INSTALLED_JS), "// installed");
    write(&dir.join(INSTALLED_LICENSE), "installed license");
    write(&dir.join(VENDOR_JS), "// vendor");
    write(&dir.join(VENDOR_LICENSE), "vendor license");

    assert_eq!(lucide::js(&dir), dir.join(INSTALLED_JS));
    assert_eq!(lucide::license(&dir), dir.join(INSTALLED_LICENSE));
    cleanup(&dir);
}

#[test]
fn falls_back_to_vendor_when_node_modules_missing() {
    let dir = temp_dir("vendor-only");
    write(&dir.join(VENDOR_JS), "// vendor");
    write(&dir.join(VENDOR_LICENSE), "vendor license");

    assert_eq!(lucide::js(&dir), dir.join(VENDOR_JS));
    assert_eq!(lucide::license(&dir), dir.join(VENDOR_LICENSE));
    cleanup(&dir);
}

#[test]
fn repo_vendor_copy_is_present_and_licensed() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let vendor_js = manifest_dir.join(VENDOR_JS);
    let vendor_license = manifest_dir.join(VENDOR_LICENSE);
    assert!(vendor_js.is_file(), "vendor lucide fallback missing");
    let js_text = std::fs::read_to_string(&vendor_js).unwrap();
    assert!(js_text.contains("lucide"));
    let license_text = std::fs::read_to_string(&vendor_license).unwrap();
    assert!(license_text.contains("ISC License"));
    assert!(license_text.contains("Lucide Icons"));
}
