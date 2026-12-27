//! 注入脚本（src/download_ui.js）行为测试：用 Node 在假 DOM + 假时钟下运行
//! tests/download_ui.mjs，覆盖进度条最短显示、导出提示时长与 a[download] 兜底上报。

use std::path::Path;
use std::process::Command;

#[test]
fn injected_script_progress_toast_and_ipc_fallback() {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let harness = Path::new(manifest).join("tests").join("download_ui.mjs");
    let output = Command::new("node")
        .arg(&harness)
        .current_dir(manifest)
        .output()
        .expect("run node (Node.js is required for this repo's tooling)");
    assert!(
        output.status.success(),
        "download_ui.mjs failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
