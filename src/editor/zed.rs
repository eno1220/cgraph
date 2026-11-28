use std::path::Path;

use anyhow::{Context, Result, ensure};
use url::Url;

pub(super) fn uri(path: &Path, ssh_host: &str, line: usize, col: usize) -> Result<String> {
    let file = Url::from_file_path(path)
        .ok()
        .context("invalid file path")?;
    let path = file.path().replace(':', "%3A");
    if ssh_host.is_empty() {
        return Ok(format!("zed://file{path}:{line}:{col}"));
    }
    ensure!(
        !ssh_host.contains(['/', '?', '#', '\\']) && !ssh_host.chars().any(char::is_whitespace),
        "invalid Zed SSH host"
    );
    let ssh = Url::parse(&format!("ssh://{ssh_host}"))?;
    ensure!(
        ssh.host_str().is_some() && ssh.password().is_none(),
        "invalid Zed SSH host"
    );
    Ok(format!("zed://ssh/{ssh_host}{path}:{line}:{col}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_file_paths_for_local_and_remote_zed() {
        let path = Path::new("/repo/a b#c.rs");
        assert_eq!(
            uri(path, "", 2, 3).unwrap(),
            "zed://file/repo/a%20b%23c.rs:2:3"
        );
        assert_eq!(
            uri(path, "me@example.org:2222", 2, 3).unwrap(),
            "zed://ssh/me@example.org:2222/repo/a%20b%23c.rs:2:3"
        );
    }
}
