//! 对照测试（tools/parity-check.mjs）判定逻辑的回归测试：用 Node 在内存中模拟响应，
//! 覆盖「正常用例两端 502 不得记 PASS」与「预期 502 错误用例保持 PASS」。

use std::path::Path;
use std::process::Command;

#[test]
fn parity_check_classifies_unverified_normal_cases() {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let harness = Path::new(manifest).join("tests").join("parity_check.mjs");
    let output = Command::new("node")
        .arg(&harness)
        .current_dir(manifest)
        .output()
        .expect("run node (Node.js is required for this repo's tooling)");
    assert!(
        output.status.success(),
        "parity_check.mjs failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
