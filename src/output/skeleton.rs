use std::io::Write;

use anyhow::Result;

use crate::{cli::Format, model::FileSymbols};

pub fn write(
    mut out: impl Write,
    mut files: Vec<FileSymbols>,
    format: Format,
    no_comments: bool,
) -> Result<()> {
    if no_comments {
        for symbol in files.iter_mut().flat_map(|file| &mut file.symbols) {
            symbol.doc_comment = None;
        }
    }
    match format {
        Format::Json => {
            let definitions: Vec<_> = files.iter().flat_map(|file| &file.symbols).collect();
            serde_json::to_writer(&mut out, &definitions)?;
            writeln!(out)?;
        }
        Format::Text => {
            for (index, file) in files.into_iter().enumerate() {
                if index > 0 {
                    writeln!(out)?;
                }
                writeln!(out, "{}", file.file_path)?;
                for symbol in file.symbols.into_iter().skip(1) {
                    if let Some(comment) = symbol.doc_comment {
                        for line in comment.lines() {
                            writeln!(out, "    {line}")?;
                        }
                    }
                    let mut lines = symbol.signature.lines();
                    if let Some(line) = lines.next() {
                        writeln!(out, "{:>4} {line}", symbol.span.start_line)?;
                    }
                    for line in lines {
                        writeln!(out, "     {line}")?;
                    }
                }
            }
        }
    }
    Ok(())
}
