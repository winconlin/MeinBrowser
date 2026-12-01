//! JavaScript-Engine. `unsafe` ist hier für JIT und Garbage Collector erlaubt.
//!
//! Siehe `docs/architektur.md`, Abschnitt 4.9.

pub mod agent;
pub mod ast;
mod async_function;
mod async_generator;
pub mod bigint;
mod bound_function;
mod buffer;
pub mod builtin;
mod builtins;
pub mod bytecode;
pub mod code_cache;
pub mod compare;
pub mod compiler;
pub mod conversion;
pub mod date;
pub mod descriptor;
mod enumerate;
mod eval;
pub mod function;
mod generator;
pub mod heap;
pub mod host;
pub mod interpreter;
mod iterator;
pub mod key;
pub mod lexer;
pub mod module;
pub mod number;
pub mod object;
pub mod operations;
pub mod operators;
pub mod parser;
pub mod platform;
pub mod pre_check;
mod promise;
pub mod realm;
pub mod reference;
pub mod regexp;
pub mod script;
mod shared;
mod template;
mod unit;
pub mod value;
mod waiting;

pub use promise::PromiseState;
