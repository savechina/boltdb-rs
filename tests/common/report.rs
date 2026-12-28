use std::path::Path;
use std::process::Command;

pub fn read(root: &Path) -> serde_json::Value {
    let output = Command::new("python3")
        .arg("scripts/verification_report.py")
        .current_dir(root)
        .output()
        .expect("decode release report");
    assert!(
        output.status.success(),
        "cannot decode report: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("parse release report")
}
