#[test]
fn smoke_script() {
    let bin = env!("CARGO_BIN_EXE_steamcompat");
    let status = std::process::Command::new("bash")
        .arg("tests/smoke.sh")
        .env("STEAMCOMPAT_BIN", bin)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .status()
        .expect("run tests/smoke.sh");
    assert!(status.success(), "tests/smoke.sh failed");
}
