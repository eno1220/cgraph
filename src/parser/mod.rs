mod c;
mod cpp;
mod ecmascript;
mod extractor;
mod go;
mod kotlin;
mod python;
mod rust;
mod swift;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use globset::GlobBuilder;
use ignore::WalkBuilder;
use rayon::prelude::*;

use crate::model::{FileSymbols, Language};
pub use extractor::LanguageExtractor;

pub fn scan(
    path: &Path,
    target: Option<&str>,
    lang: Option<Language>,
) -> Result<(PathBuf, Vec<FileSymbols>)> {
    let path = path
        .canonicalize()
        .with_context(|| format!("cannot open {}", path.display()))?;
    let root = if path.is_file() {
        path.parent()
            .context("source file has no parent")?
            .to_owned()
    } else {
        path.clone()
    };
    let glob = target
        .map(|value| {
            GlobBuilder::new(value.trim_start_matches("./"))
                .literal_separator(true)
                .build()
        })
        .transpose()?
        .map(|pattern| pattern.compile_matcher());
    let mut paths = Vec::new();
    for entry in WalkBuilder::new(&path)
        .require_git(false)
        .filter_entry(|entry| entry.depth() == 0 || entry.file_name() != ".git")
        .build()
    {
        let entry = entry?;
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let relative = entry.path().strip_prefix(&root)?;
        let Some(language) = language(relative) else {
            continue;
        };
        if lang.is_some_and(|lang| lang != language) {
            continue;
        }
        if let Some(target) = target {
            let prefix = target.trim_start_matches("./");
            let relative_match = relative.starts_with(prefix)
                || glob.as_ref().is_some_and(|glob| glob.is_match(relative));
            let absolute_match =
                Path::new(target).is_absolute() && entry.path().starts_with(target);
            if !relative_match && !absolute_match {
                continue;
            }
        }
        paths.push((relative.to_string_lossy().into_owned(), language));
    }
    paths.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let files = paths
        .into_par_iter()
        .map(|(relative, language)| {
            let path = root.join(&relative);
            let source = std::fs::read_to_string(&path)
                .with_context(|| format!("cannot read {}", path.display()))?;
            extractor::Grammar(language).extract(&relative, &source)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((root, files))
}

fn language(path: &Path) -> Option<Language> {
    Some(match path.extension()?.to_str()? {
        "c" | "h" => Language::C,
        "C" | "H" | "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" | "ipp" | "inl" => Language::Cpp,
        "rs" => Language::Rust,
        "go" => Language::Go,
        "js" | "jsx" | "mjs" | "cjs" => Language::Javascript,
        "ts" | "tsx" | "mts" | "cts" => Language::Typescript,
        "py" | "pyi" => Language::Python,
        "swift" => Language::Swift,
        "kt" | "kts" => Language::Kotlin,
        _ => return None,
    })
}
