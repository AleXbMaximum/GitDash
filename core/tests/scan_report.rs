use std::process::Command;

#[test]
fn an_empty_readable_root_is_distinct_from_an_unavailable_one() {
    let root = std::env::temp_dir().join(format!("gitdash-scan-report-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let scan = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gitdash"))
            .arg("--root")
            .arg(&root)
            .arg("--root")
            .arg(root.join("offline"))
            .arg("--json")
            .args(args)
            .env("GITDASH_LOG_DIR", root.join("logs"))
            .output()
            .unwrap()
    };
    let plain = scan(&[]);
    let report = scan(&["--scan-report"]);
    std::fs::remove_dir_all(root).unwrap();
    for output in [&plain, &report] {
        assert!(output.status.success(), "{:?}", output);
    }
    assert_eq!(String::from_utf8(plain.stdout).unwrap().trim(), "[]");
    assert_eq!(
        String::from_utf8(report.stdout).unwrap().trim(),
        r#"{"repositories":[],"unavailable":[1]}"#
    );
}
