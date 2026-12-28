//! The `localtt` binary as someone starts it from a shell.

use std::process::Command;

#[test]
fn without_a_subcommand_it_serves_and_a_failed_start_says_why() {
    // Arrange
    let data = tempfile::tempdir().expect("a temporary data directory");

    // Act
    let output = Command::new(env!("CARGO_BIN_EXE_localtt"))
        .arg("--data")
        .arg(data.path())
        .output()
        .expect("the binary runs");

    // Assert
    let printed = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{printed}");
    assert!(printed.contains("pass --create"), "{printed}");
}
