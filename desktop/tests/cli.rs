use std::process::Command;

#[test]
fn version_flag_prints_display_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_xiaogit-desktop"))
        .arg("--version")
        .output()
        .expect("run xiaogit-desktop --version");
    assert!(output.status.success(), "exit status: {:?}", output.status);
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "1.1.2");
}

#[test]
fn license_flag_prints_bundled_lucide_license() {
    let output = Command::new(env!("CARGO_BIN_EXE_xiaogit-desktop"))
        .arg("--license")
        .output()
        .expect("run xiaogit-desktop --license");
    assert!(output.status.success(), "exit status: {:?}", output.status);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("ISC License"), "stdout: {text}");
    assert!(text.contains("Lucide Icons"), "stdout: {text}");
}
