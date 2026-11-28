use serde::{Deserialize, Serialize};

use super::EdgeKind;

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SymbolId(pub String);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    clap::ValueEnum,
)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    C,
    Cpp,
    Rust,
    Go,
    #[value(alias = "js", alias = "jsx")]
    Javascript,
    #[value(alias = "ts", alias = "tsx")]
    Typescript,
    #[value(alias = "py")]
    Python,
    Swift,
    #[value(alias = "kt")]
    Kotlin,
}

impl Language {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::C => "C",
            Self::Cpp => "C++",
            Self::Rust => "Rust",
            Self::Go => "Go",
            Self::Javascript => "JavaScript",
            Self::Typescript => "TypeScript",
            Self::Python => "Python",
            Self::Swift => "Swift",
            Self::Kotlin => "Kotlin",
        }
    }

    pub(crate) fn is_ecmascript(self) -> bool {
        matches!(self, Self::Javascript | Self::Typescript)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolKind {
    Module,
    Struct,
    Class,
    Enum,
    Trait,
    Function,
    Method,
    TypeAlias,
    Macro,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub start_line: usize,
    pub start_col: usize,
    pub end_line: usize,
    pub end_col: usize,
    pub start_byte: usize,
    pub end_byte: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolDef {
    pub id: SymbolId,
    pub name: String,
    pub qualified_name: String,
    pub kind: SymbolKind,
    pub language: Language,
    pub file_path: String,
    pub span: Span,
    #[serde(skip)]
    pub(crate) name_span: Option<Span>,
    pub signature: String,
    pub doc_comment: Option<String>,
    pub parent: Option<SymbolId>,
    pub children: Vec<SymbolId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawReference {
    pub from_symbol: SymbolId,
    pub target_name: String,
    pub kind: EdgeKind,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileSymbols {
    pub file_path: String,
    pub language: Language,
    pub imports: Vec<String>,
    pub symbols: Vec<SymbolDef>,
    pub references: Vec<RawReference>,
    #[serde(skip)]
    pub(crate) source_fingerprint: Option<u64>,
}

pub(crate) fn source_fingerprint(source: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};

    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    hasher.finish()
}
