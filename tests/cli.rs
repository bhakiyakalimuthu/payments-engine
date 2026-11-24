use std::{fs, path::Path, process::Command};

#[test]
fn processes_spent_deposit_chargeback() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));

    let input = root.join("tests/data/spent_deposit_chargeback.csv");
    let expected = fs::read(root.join("tests/data/spent_deposit_chargeback_expected.csv")).unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_payments-engine"))
        .arg(input)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "Process failed: {}",
        String::from_utf8_lossy(&output.stderr),
    );

    assert_eq!(output.stdout, expected);
    assert!(
        output.stderr.is_empty(),
        "Unexpected diagnostics: {}",
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
fn rejects_missing_input_argument() {
    let output = Command::new(env!("CARGO_BIN_EXE_payments-engine"))
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(output.stdout.is_empty());

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Usage:"));
}

#[test]
fn rejects_extra_arguments() {
    let output = Command::new(env!("CARGO_BIN_EXE_payments-engine"))
        .args(["first.csv", "second.csv"])
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(output.stdout.is_empty());

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Usage:"));
}

#[test]
fn rejects_missing_input_file() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));

    let output = Command::new(env!("CARGO_BIN_EXE_payments-engine"))
        .arg(root.join("tests/data/does-not-exist.csv"))
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(output.stdout.is_empty());

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Cannot open"));
}

#[test]
fn rejects_invalid_input_without_writing_balances() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));

    let output = Command::new(env!("CARGO_BIN_EXE_payments-engine"))
        .arg(root.join("tests/data/invalid_amount.csv"))
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(output.stdout.is_empty());

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Cannot process input"));
}

#[test]
fn chargeback_ignores_supplied_amounts() {
    let output = Command::new(env!("CARGO_BIN_EXE_payments-engine"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .arg("tests/data/chargeback.csv")
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr),
    );
    assert!(output.stderr.is_empty());

    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "client,available,held,total,locked\n",
            "1,-8.0000,0.0000,-8.0000,true\n",
        ),
    );
}
#[test]
fn unknown_type_after_valid_deposit_produces_no_report() {
    let output = Command::new(env!("CARGO_BIN_EXE_payments-engine"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .arg("tests/data/unknown_type.csv")
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(output.stdout.is_empty());

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Cannot process input"));
}
