//! HTML-Tokenizer und Baumaufbau nach dem WHATWG HTML Standard.
//!
//! Siehe `docs/architektur.md`, Abschnitt 4.4. Grundlage ist die Datei
//! `source` aus `whatwg/html`, Commit
//! `b342939ba3b7e40041655fb926f6e41b54fe47ef` (22.10.2026), Kapitel
//! „Parsing HTML documents“.

#![forbid(unsafe_code)]

pub mod encoding;
mod entities;
pub mod error;
pub mod tokenizer;
pub mod tree_builder;

pub use entities::named_character_reference;
pub use error::{ErrorCode, ParseError};
pub use tokenizer::{Attribute, Doctype, Tag, Token, Tokenizer, TokenizerState};
pub use tree_builder::{
    DocumentParser, FragmentParser, MAX_PARSED_BYTES, Options, Parsed, Pause, PendingElement,
    ScriptingMode, Written, parse_bytes, parse_document, parse_fragment,
};
