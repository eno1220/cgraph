use std::{path::Path, process::Command};

fn skeleton(language: &str, flags: &[&str]) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(language);
    let result = Command::new(env!("CARGO_BIN_EXE_cgraph"))
        .arg("skeleton")
        .arg(root)
        .args(flags)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

#[test]
fn skeleton_snapshots() {
    for language in [
        "c",
        "cpp",
        "rust",
        "go",
        "javascript",
        "typescript",
        "python",
        "swift",
        "kotlin",
    ] {
        insta::assert_snapshot!(format!("{language}_text"), skeleton(language, &[]));
        let json: serde_json::Value =
            serde_json::from_str(&skeleton(language, &["--format", "json"])).unwrap();
        insta::assert_snapshot!(
            format!("{language}_json"),
            serde_json::to_string_pretty(&json).unwrap()
        );
    }
}

#[test]
fn skeleton_respects_filters_and_gitignore() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::create_dir(root.join("src")).unwrap();
    std::fs::write(root.join(".gitignore"), "ignored.rs\n").unwrap();
    std::fs::write(root.join("ignored.rs"), "fn hidden() {}").unwrap();
    std::fs::write(root.join("src/test.rs"), "/// Omit this\nfn visible() {}").unwrap();
    std::fs::write(root.join("src/test.c"), "int c_symbol(void) {}").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_cgraph"))
        .arg("skeleton")
        .arg(root)
        .args(["--lang", "rust", "--target", "src/**", "--no-comments"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "src/test.rs\n   2 fn visible()\n"
    );
    let (_, all) = cgraph::parser::scan(root, None, None).unwrap();
    assert_eq!(all.len(), 2);
}
