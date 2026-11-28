use std::{
    fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Command, Stdio},
};

use cgraph::model::CodeGraph;
use url::Url;

fn subgraph(root: &Path, depth: &str, direction: &str) -> Vec<String> {
    let result = Command::new(env!("CARGO_BIN_EXE_cgraph"))
        .args(["subgraph", "focus"])
        .arg(root)
        .args([
            "--depth",
            depth,
            "--direction",
            direction,
            "--format",
            "json",
            "--resolver",
            "heuristic",
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let graph: CodeGraph = serde_json::from_slice(&result.stdout).unwrap();
    graph.nodes.into_iter().map(|node| node.name).collect()
}

#[test]
fn subgraph_walks_each_direction_to_the_requested_depth() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("code.rs"),
        "
        fn upstream() { caller(); }
        fn caller() { focus(); unrelated(); }
        fn focus() { callee(); }
        fn callee() { downstream(); }
        fn downstream() {}
        fn unrelated() {}
    ",
    )
    .unwrap();
    assert_eq!(subgraph(dir.path(), "1", "in"), ["caller", "focus"]);
    assert_eq!(subgraph(dir.path(), "1", "out"), ["focus", "callee"]);
    assert_eq!(
        subgraph(dir.path(), "2", "in"),
        ["upstream", "caller", "focus"]
    );
    assert_eq!(
        subgraph(dir.path(), "2", "out"),
        ["focus", "callee", "downstream"]
    );
    assert_eq!(
        subgraph(dir.path(), "2", "both"),
        ["upstream", "caller", "focus", "callee", "downstream"]
    );
}

#[test]
fn serve_rejects_invalid_focus_arguments() {
    let dir = tempfile::tempdir().unwrap();
    for (args, error) in [
        (vec!["--focus-line", "1"], "--focus-file"),
        (
            vec!["--focus-file", "sample.c", "--focus-line", "0"],
            "--focus-line",
        ),
        (vec!["--focus-file", "../sample.c"], "repository-relative"),
        (vec!["--focus-file", "/sample.c"], "repository-relative"),
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_cgraph"))
            .arg("serve")
            .arg(dir.path())
            .args(args)
            .output()
            .unwrap();
        assert!(!result.status.success());
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains(error), "{stderr}");
    }
}

#[test]
fn serve_prints_the_launch_url_with_the_requested_view() {
    let dir = tempfile::tempdir().unwrap();
    let file = "処理 sample.c";
    fs::write(dir.path().join(file), "int main(void) { return 0; }\n").unwrap();
    for (args, expected) in [
        (vec![], vec![]),
        (vec!["--focus-file", file], vec![("focus-file", file)]),
        (
            vec!["--graph-only", "--focus-file", file, "--focus-line", "1"],
            vec![
                ("graph-only", "true"),
                ("focus-file", file),
                ("focus-line", "1"),
            ],
        ),
    ] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_cgraph"))
            .arg("serve")
            .arg(dir.path())
            .args(["--port", "0"])
            .args(args)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        let read = BufReader::new(child.stdout.take().unwrap()).read_line(&mut line);
        child.kill().ok();
        child.wait().unwrap();
        read.unwrap();
        let url = Url::parse(line.trim().strip_prefix("cgraph listening on ").unwrap()).unwrap();
        assert_eq!(url.host_str(), Some("127.0.0.1"));
        assert_ne!(url.port(), Some(0));
        let expected: Vec<_> = expected
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect();
        assert_eq!(url.query_pairs().into_owned().collect::<Vec<_>>(), expected);
    }
}
