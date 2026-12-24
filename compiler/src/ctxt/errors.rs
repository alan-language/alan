use crate::{
    codegen::llvm::errors::CodegenError, flow::errors::ControlFlowError, lex::errors::LexError,
    link::errors::LinkError, parse::errors::ParseError, repr::errors::ReprError,
    resolve::errors::ResolveError, tycheck::errors::TypeCheckError,
};
use inkwell::support::LLVMString;
use miette::Diagnostic;
use std::io;
use thiserror::Error;

use crate::ctxt::opt::VALID_OPT_LEVELS;

/// Argument parsing error
#[derive(Error, Diagnostic, Debug)]
pub enum ArgumentError {
    #[error("invalid optimization level `{0}`. Use one of these: {VALID_OPT_LEVELS:?}")]
    InvalidOptLevel(char),
    #[error("Invalid emit kind: {0}. Available options: asm, obj, ir.")]
    InvalidEmitKind(String)
}

/// Defines compile error
#[derive(Error, Diagnostic, Debug)]
pub enum CompileError {
    #[error(transparent)]
    #[diagnostic(transparent)]
    Argument(#[from] ArgumentError),
    #[error(transparent)]
    #[diagnostic(transparent)]
    Lex(#[from] LexError),
    #[error(transparent)]
    #[diagnostic(transparent)]
    Parse(#[from] ParseError),
    #[error(transparent)]
    #[diagnostic(transparent)]
    Resolve(#[from] ResolveError),
    #[error(transparent)]
    #[diagnostic(transparent)]
    TypeCheck(#[from] TypeCheckError),
    #[error(transparent)]
    #[diagnostic(transparent)]
    ControlFlow(#[from] ControlFlowError),
    #[error(transparent)]
    #[diagnostic(transparent)]
    Repr(#[from] ReprError),
    #[error(transparent)]
    #[diagnostic(transparent)]
    Codegen(#[from] CodegenError),
    #[error(transparent)]
    Llvm(#[from] LLVMString),
    #[error(transparent)]
    Link(#[from] LinkError),
    #[error(transparent)]
    IO(#[from] io::Error),
}
