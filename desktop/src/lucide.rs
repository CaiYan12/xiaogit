//! lucide 资源定位：优先 `node_modules/lucide` 安装副本，缺失时回退工程内 `vendor/` 副本（ISC）。

use std::path::{Path, PathBuf};

/// `node_modules` 中的 lucide 脚本（相对 `desktop/`）。
const INSTALLED_JS: &str = "../node_modules/lucide/dist/umd/lucide.min.js";
/// `node_modules` 中的 lucide 许可文件（相对 `desktop/`）。
const INSTALLED_LICENSE: &str = "../node_modules/lucide/LICENSE";
/// 工程内 vendor 回退副本（相对 `desktop/`）。
const VENDOR_JS: &str = "vendor/lucide.min.js";
/// 工程内 vendor 许可文件（相对 `desktop/`）。
const VENDOR_LICENSE: &str = "vendor/LICENSE";

/// 要嵌入为 `/icons.js` 的 lucide 脚本路径。
pub fn js(manifest_dir: &Path) -> PathBuf {
    pick(manifest_dir, INSTALLED_JS, VENDOR_JS)
}

/// 随包分发的 lucide 许可文件路径。
pub fn license(manifest_dir: &Path) -> PathBuf {
    pick(manifest_dir, INSTALLED_LICENSE, VENDOR_LICENSE)
}

fn pick(manifest_dir: &Path, installed: &str, vendor: &str) -> PathBuf {
    let installed = manifest_dir.join(installed);
    if installed.is_file() {
        installed
    } else {
        manifest_dir.join(vendor)
    }
}
