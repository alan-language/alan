use crate::lex::span::Span;
use std::fmt::Debug;

/// Represents token kind
#[derive(Debug, PartialEq, Clone, Eq, Copy)]
pub enum TokenKind {
    If,          // `if` keyword
    Else,        // `else` keyword
    Case,        // `case` keyword
    While,       // `while` keyword
    For,         // `for` keyword
    Break,       // `break` keyword
    Continue,    // `continue` keyword
    Return,      // `return` keyword
    Defer,       // `defer` keyword
    Struct,      // `struct` keyword
    Enum,        // `enum` keyword
    Union,       // `union` keyword
    Extern,      // `extern` keyword
    As,          // `as` keyword
    SizeOf,      // `size_of` keyword
    True,        // `true` keyword
    False,       // `false` keyword
    Nil,         // `nil` keyword
    Plus,        // +
    Minus,       // -
    Star,        // *
    Slash,       // /
    Percent,     // %
    Amp,         // &
    Bar,         // |
    Caret,       // ^
    Bang,        // !
    DoubleEq,    // ==
    BangEq,      // !=
    Eq,          // =
    Walrus,      // :=
    PlusEq,      // +=
    MinusEq,     // -=
    StarEq,      // *=
    SlashEq,     // /=
    PercentEq,   // %=
    AmpEq,       // &=
    BarEq,       // |=
    CaretEq,     // ^=
    Lt,          // <
    Le,          // <=
    Shl,         // <<
    Gt,          // >
    Ge,          // >=
    Shr,         // >>
    Arrow,       // ->
    Dot,         // .
    Comma,       // ,
    Semi,        // ;
    Colon,       // :
    DoubleColon, // ::
    DoubleAmp,   // &&
    DoubleBar,   // ||
    Lparen,      // (
    Rparen,      // )
    Lbracket,    // [
    Rbracket,    // ]
    Lbrace,      // {
    Rbrace,      // }
    DotParen,    // .(
    DotBracket,  // .[
    DotBrace,    // .{
    Hash,        // #
    Number,      // any number
    String,      // "quoted text"
    Char,        // 'a'
    Id,          // identifier
}

/// Represents a lexical analysis structural unit
#[derive(Debug, PartialEq, Clone, Eq)]
pub struct Token {
    pub span: Span,
    pub kind: TokenKind,
    pub lexeme: String,
}

impl Token {
    /// Creates a new token
    pub fn new(span: Span, kind: TokenKind, lexeme: String) -> Self {
        Self { span, kind, lexeme }
    }
}
