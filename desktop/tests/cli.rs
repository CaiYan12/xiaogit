use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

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

#[test]
fn serve_flag_runs_builtin_service_without_window() {
    // 选一个空闲端口，经 XIAOGIT_PORT 覆盖。
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let mut child = Command::new(env!("CARGO_BIN_EXE_xiaogit-desktop"))
        .arg("--serve")
        .env("XIAOGIT_PORT", port.to_string())
        .env_remove("DEEPSEEK_API_KEY")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn xiaogit-desktop --serve");

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut body = String::new();
    let mut ready = false;
    while Instant::now() < deadline {
        if child.try_wait().expect("poll --serve child").is_some() {
            break;
        }
        if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) {
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let request = format!(
                "GET /status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(request.as_bytes()).unwrap();
            let mut response = String::new();
            let _ = stream.read_to_string(&mut response);
            if let Some((_, payload)) = response.split_once("\r\n\r\n") {
                body = payload.to_string();
                ready = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    let _ = child.kill();
    let output = child.wait_with_output().expect("wait for --serve child");
    assert!(
        ready,
        "built-in service did not answer /status; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains(&format!("http://127.0.0.1:{port}")),
        "stdout: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(body, r#"{"ready":false}"#);
}
