pub mod errors;
pub mod span;
pub mod token;

use crate::{
    ctxt::{CompileCtxt, source_map::FileId},
    lex::{
        errors::LexError,
        span::Span,
        token::{Token, TokenKind},
    },
};
use miette::NamedSource;
use std::{str::Chars, sync::Arc};

pub type LexResult<T> = Result<T, LexError>;

/// Defines a lexer, an entity that eats
/// chars buffer and spits out tokens
pub struct Lexer<'a, 'b> {
    ctxt: &'a CompileCtxt,
    file: FileId,
    chars: Chars<'b>,
    bytes: usize,
    current: Option<char>,
    next: Option<char>,
}

impl<'a, 'b> Lexer<'a, 'b> {
    pub fn new(ctxt: &'a CompileCtxt, file: FileId, source: &'b str) -> Self {
        let mut chars = source.chars();
        let (current, next) = (chars.next(), chars.next());
        Self {
            ctxt,
            file,
            chars,
            current,
            next,
            bytes: 0,
        }
    }

    fn named_source(&self) -> Arc<NamedSource<String>> {
        self.ctxt.source_map.get(self.file).clone()
    }

    /// Takes step in a chars iterator, increments index
    fn advance(&mut self) {
        let char = self.current.take().unwrap();
        self.bytes += char.len_utf8();

        self.current = self.next.take();
        self.next = self.chars.next();
    }

    fn advance_with(&mut self, tk: TokenKind, lexeme: &str) -> LexResult<Token> {
        let before = self.bytes;
        self.advance();
        let after = self.bytes;

        Ok(Token::new(
            Span {
                file: self.file,
                span: (before..after).into(),
            },
            tk,
            lexeme.to_string(),
        ))
    }

    fn advance_twice_with(&mut self, tk: TokenKind, lexeme: &str) -> LexResult<Token> {
        let before = self.bytes;
        self.advance();
        self.advance();
        let after = self.bytes;

        Ok(Token::new(
            Span {
                file: self.file,
                span: (before..after).into(),
            },
            tk,
            lexeme.to_string(),
        ))
    }

    fn scan_unicode_codepoint(&mut self, small: bool) -> LexResult<char> {
        let start_location = self.bytes - 1;

        let hex_digits_amount = if small { 4 } else { 8 };

        if self.current != Some('{') {
            return Err(LexError::InvalidEscapeSequence {
                src: self.named_source(),
                span: (start_location..self.bytes).into(),
                cause: "expected unicode codepoint start `{`.".into(),
            });
        }
        self.advance();

        let mut buffer = String::new();
        for _ in 0..hex_digits_amount {
            match self.current {
                Some(ch) => {
                    if !ch.is_ascii_hexdigit() {
                        return Err(LexError::InvalidEscapeSequence {
                            src: self.named_source(),
                            span: (start_location..self.bytes).into(),
                            cause: "expected hex digit.".into(),
                        });
                    }
                    self.advance();
                    buffer.push(ch);
                }
                None => {
                    return Err(LexError::InvalidEscapeSequence {
                        src: self.named_source(),
                        span: (start_location..self.bytes).into(),
                        cause: "unexpected eof.".into(),
                    });
                }
            }
        }

        if self.current != Some('}') {
            return Err(LexError::InvalidEscapeSequence {
                src: self.named_source(),
                span: (start_location..self.bytes).into(),
                cause: "expected unicode codepoint end `}`.".into(),
            });
        }
        self.advance();

        match char::from_u32(u32::from_str_radix(&buffer, 16).expect("Invalid hex")) {
            Some(c) => Ok(c),
            None => Err(LexError::InvalidEscapeSequence {
                src: self.named_source(),
                span: (start_location..self.bytes).into(),
                cause: "failed to convert `unciode char` into `u32`.".into(),
            }),
        }
    }

    fn scan_byte_codepoint(&mut self) -> LexResult<char> {
        let start_location = self.bytes - 1;

        if self.current != Some('{') {
            return Err(LexError::InvalidEscapeSequence {
                src: self.named_source(),
                span: (start_location..self.bytes).into(),
                cause: "expected byte codepoint start `{`.".into(),
            });
        }
        self.advance();

        let mut buffer = String::new();
        for _ in 0..2 {
            match self.current {
                Some(ch) => {
                    if !ch.is_ascii_hexdigit() {
                        return Err(LexError::InvalidEscapeSequence {
                            src: self.named_source(),
                            span: (start_location..self.bytes).into(),
                            cause: "expected hex digit.".into(),
                        });
                    }
                    self.advance();
                    buffer.push(ch);
                }
                None => {
                    return Err(LexError::InvalidEscapeSequence {
                        src: self.named_source(),
                        span: (start_location..self.bytes).into(),
                        cause: "unexpected eof.".into(),
                    });
                }
            }
        }

        if self.current != Some('}') {
            return Err(LexError::InvalidEscapeSequence {
                src: self.named_source(),
                span: (start_location..self.bytes).into(),
                cause: "expected byte codepoint end `}`.".into(),
            });
        }
        self.advance();

        match char::from_u32(u32::from_str_radix(&buffer, 16).expect("Invalid hex")) {
            Some(c) => Ok(c),
            None => Err(LexError::InvalidEscapeSequence {
                src: self.named_source(),
                span: (start_location..self.bytes).into(),
                cause: "failed to convert `unciode char` into `u32`.".into(),
            }),
        }
    }

    fn advance_escape_sequence(&mut self) -> LexResult<char> {
        // Eating `\`
        self.advance();

        let ch = self.current;
        self.advance();

        match ch {
            Some('n') => Ok('\n'),
            Some('r') => Ok('\r'),
            Some('t') => Ok('\t'),
            Some('0') => Ok('\0'),
            Some('"') => Ok('"'),
            Some('\'') => Ok('\''),
            Some('`') => Ok('`'),
            Some('\\') => Ok('\\'),
            Some('u') => self.scan_unicode_codepoint(true),
            Some('U') => self.scan_unicode_codepoint(false),
            Some('x') => self.scan_byte_codepoint(),
            _ => Err(LexError::UnknownEscapeSequence {
                src: self.named_source(),
                span: (self.bytes - 1..self.bytes).into(),
            }),
        }
    }

    fn advance_string(&mut self) -> LexResult<Token> {
        // Eating `"`
        let start = self.bytes;
        self.advance();

        let mut buffer = String::new();
        while self.current != Some('"') {
            match &self.current {
                Some('\\') => buffer.push(self.advance_escape_sequence()?),
                Some(_) => {
                    buffer.push(self.current.unwrap());
                    self.advance();
                }
                None => {
                    return Err(LexError::UnclosedStringQuotes {
                        src: self.named_source(),
                        span: (start..self.bytes).into(),
                    });
                }
            }
        }

        // Eating `"`
        self.advance();
        let end = self.bytes;
        Ok(Token::new(
            Span {
                file: self.file,
                span: (start..end).into(),
            },
            TokenKind::String,
            buffer,
        ))
    }

    // todo: merge `advance_string` and `advance_char`
    fn advance_char(&mut self) -> LexResult<Token> {
        // Eating `'`
        let start = self.bytes;
        self.advance();

        let mut buffer = String::new();
        while self.current != Some('\'') {
            match &self.current {
                Some('\\') => buffer.push(self.advance_escape_sequence()?),
                Some(_) => {
                    buffer.push(self.current.unwrap());
                    self.advance();
                }
                None => {
                    return Err(LexError::UnclosedCharQuotes {
                        src: self.named_source(),
                        span: (start..self.bytes).into(),
                    });
                }
            }
        }

        if buffer.len() != 1 {
            return Err(LexError::InvalidCharLiteral {
                src: self.named_source(),
                span: (start..self.bytes).into(),
            });
        }

        // Eating `'`
        self.advance();
        let end = self.bytes;
        Ok(Token::new(
            Span {
                file: self.file,
                span: (start..end).into(),
            },
            TokenKind::Char,
            buffer,
        ))
    }

    fn eat_digits(&mut self, buffer: &mut String) {
        loop {
            if self.is_digit() {
                buffer.push(self.current.unwrap());
                self.advance();
                continue;
            }

            if self.current == Some('_') {
                self.advance();
                continue;
            }

            break;
        }
    }

    fn advance_number(&mut self) -> Token {
        let start = self.bytes;

        let mut buffer = String::new();

        self.eat_digits(&mut buffer);

        if self.current == Some('.') && self.next != Some('.') {
            self.advance();
            buffer.push('.');
            self.eat_digits(&mut buffer);
        }

        if matches!(self.current, Some('e') | Some('E')) {
            buffer.push(self.current.unwrap());
            self.advance();

            if matches!(self.current, Some('+') | Some('-')) {
                buffer.push(self.current.unwrap());
                self.advance();
            }

            self.eat_digits(&mut buffer);
        }

        Token::new(
            Span {
                file: self.file,
                span: (start..self.bytes).into(),
            },
            TokenKind::Number,
            buffer,
        )
    }

    fn token_kind_for_id(value: &str) -> TokenKind {
        match value {
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "case" => TokenKind::Case,
            "while" => TokenKind::While,
            "for" => TokenKind::For,
            "break" => TokenKind::Break,
            "continue" => TokenKind::Continue,
            "return" => TokenKind::Return,
            "defer" => TokenKind::Defer,
            "struct" => TokenKind::Struct,
            "enum" => TokenKind::Enum,
            "union" => TokenKind::Union,
            "extern" => TokenKind::Extern,
            "as" => TokenKind::As,
            "size_of" => TokenKind::SizeOf,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            "nil" => TokenKind::Nil,
            _ => TokenKind::Id,
        }
    }

    fn advance_id_or_kw(&mut self) -> Token {
        let start = self.bytes;
        let mut buffer = String::new();
        while (self.is_id_letter() || self.is_digit()) && !self.is_eof() {
            buffer.push(self.current.unwrap());
            self.advance();
        }
        let end = self.bytes;

        Token::new(
            Span {
                file: self.file,
                span: (start..end).into(),
            },
            Self::token_kind_for_id(&buffer),
            buffer,
        )
    }

    fn skip_comment(&mut self) {
        // Eating `//`
        self.advance();
        self.advance();

        while self.current != Some('\n') && !self.is_eof() {
            self.advance();
        }
    }

    fn skip_multiline_comment(&mut self) -> LexResult<()> {
        // Eating `/*`
        let start = self.bytes;
        self.advance();
        self.advance();

        while !(self.current == Some('*') && self.next == Some('/')) {
            if self.is_eof() {
                return Err(LexError::UnterminatedComment {
                    src: self.named_source(),
                    span: (start..self.bytes).into(),
                });
            } else {
                self.advance();
            }
        }

        // Eating `*/`
        self.advance();
        self.advance();

        Ok(())
    }

    fn skip_trivia(&mut self) -> LexResult<()> {
        loop {
            // Skipping whitespaces
            while self.is_whitespace() {
                self.advance();
            }

            // Skipping comments
            if self.current == Some('/') {
                match self.next {
                    Some('*') => self.skip_multiline_comment()?,
                    Some('/') => self.skip_comment(),
                    _ => break,
                }
                continue;
            }

            break;
        }

        Ok(())
    }

    /// Returns true if char is ` `, `\n`, `\t` or `\r`
    #[allow(clippy::match_like_matches_macro)]
    fn is_whitespace(&self) -> bool {
        match self.current {
            Some(' ') | Some('\n') | Some('\t') | Some('\r') => true,
            _ => false,
        }
    }

    /// Returns `true` if char is letter or underscore
    #[allow(clippy::match_like_matches_macro)]
    fn is_id_letter(&self) -> bool {
        match self.current {
            Some(it) if it.is_ascii_alphabetic() || it == '_' => true,
            _ => false,
        }
    }

    /// Returns `true` if current char is ascii digit
    #[allow(clippy::match_like_matches_macro)]
    fn is_digit(&self) -> bool {
        match self.current {
            Some(it) if it.is_ascii_digit() => true,
            _ => false,
        }
    }

    /// Returns `true` if `current` is `None`
    fn is_eof(&self) -> bool {
        self.current.is_none()
    }
}

/// Iterator implementation
impl<'a, 'b> Iterator for Lexer<'a, 'b> {
    type Item = LexResult<Token>;

    fn next(&mut self) -> Option<Self::Item> {
        if let Err(e) = self.skip_trivia() {
            return Some(Err(e));
        }

        match (self.current, self.next) {
            (Some('+'), Some('=')) => Some(self.advance_twice_with(TokenKind::PlusEq, "+=")),
            (Some('-'), Some('=')) => Some(self.advance_twice_with(TokenKind::MinusEq, "-=")),
            (Some('*'), Some('=')) => Some(self.advance_twice_with(TokenKind::StarEq, "*=")),
            (Some('/'), Some('=')) => Some(self.advance_twice_with(TokenKind::SlashEq, "/=")),
            (Some('%'), Some('=')) => Some(self.advance_twice_with(TokenKind::PercentEq, "%=")),
            (Some('&'), Some('=')) => Some(self.advance_twice_with(TokenKind::AmpEq, "&=")),
            (Some('|'), Some('=')) => Some(self.advance_twice_with(TokenKind::BarEq, "|=")),
            (Some('^'), Some('=')) => Some(self.advance_twice_with(TokenKind::CaretEq, "^=")),
            (Some(':'), Some('=')) => Some(self.advance_twice_with(TokenKind::Walrus, ":=")),
            (Some('='), Some('=')) => Some(self.advance_twice_with(TokenKind::DoubleEq, "==")),
            (Some('!'), Some('=')) => Some(self.advance_twice_with(TokenKind::BangEq, "!=")),
            (Some('>'), Some('=')) => Some(self.advance_twice_with(TokenKind::Ge, ">=")),
            (Some('<'), Some('=')) => Some(self.advance_twice_with(TokenKind::Le, "<=")),
            (Some('>'), Some('>')) => Some(self.advance_twice_with(TokenKind::Shr, ">>")),
            (Some('<'), Some('<')) => Some(self.advance_twice_with(TokenKind::Shl, "<<")),
            (Some('-'), Some('>')) => Some(self.advance_twice_with(TokenKind::Arrow, "->")),
            (Some(':'), Some(':')) => Some(self.advance_twice_with(TokenKind::DoubleColon, "::")),
            (Some('&'), Some('&')) => Some(self.advance_twice_with(TokenKind::DoubleAmp, "&&")),
            (Some('|'), Some('|')) => Some(self.advance_twice_with(TokenKind::DoubleBar, "||")),
            (Some('.'), Some('(')) => Some(self.advance_twice_with(TokenKind::DotParen, ".(")),
            (Some('.'), Some('[')) => Some(self.advance_twice_with(TokenKind::DotBracket, ".[")),
            (Some('.'), Some('{')) => Some(self.advance_twice_with(TokenKind::DotBrace, ".{")),
            (Some('+'), _) => Some(self.advance_with(TokenKind::Plus, "+")),
            (Some('-'), _) => Some(self.advance_with(TokenKind::Minus, "-")),
            (Some('*'), _) => Some(self.advance_with(TokenKind::Star, "*")),
            (Some('/'), _) => Some(self.advance_with(TokenKind::Slash, "/")),
            (Some('%'), _) => Some(self.advance_with(TokenKind::Percent, "%")),
            (Some('&'), _) => Some(self.advance_with(TokenKind::Amp, "&")),
            (Some('|'), _) => Some(self.advance_with(TokenKind::Bar, "|")),
            (Some('^'), _) => Some(self.advance_with(TokenKind::Caret, "^")),
            (Some('!'), _) => Some(self.advance_with(TokenKind::Bang, "!")),
            (Some('>'), _) => Some(self.advance_with(TokenKind::Gt, ">")),
            (Some('<'), _) => Some(self.advance_with(TokenKind::Lt, "<")),
            (Some('.'), _) => Some(self.advance_with(TokenKind::Dot, ".")),
            (Some(','), _) => Some(self.advance_with(TokenKind::Comma, ",")),
            (Some(';'), _) => Some(self.advance_with(TokenKind::Semi, ";")),
            (Some(':'), _) => Some(self.advance_with(TokenKind::Colon, ":")),
            (Some('='), _) => Some(self.advance_with(TokenKind::Eq, "=")),
            (Some('('), _) => Some(self.advance_with(TokenKind::Lparen, "(")),
            (Some(')'), _) => Some(self.advance_with(TokenKind::Rparen, ")")),
            (Some('['), _) => Some(self.advance_with(TokenKind::Lbracket, "[")),
            (Some(']'), _) => Some(self.advance_with(TokenKind::Rbracket, "]")),
            (Some('{'), _) => Some(self.advance_with(TokenKind::Lbrace, "{")),
            (Some('}'), _) => Some(self.advance_with(TokenKind::Rbrace, "}")),
            (Some('#'), _) => Some(self.advance_with(TokenKind::Hash, "#")),
            (Some('"'), _) => Some(self.advance_string()),
            (Some('\''), _) => Some(self.advance_char()),
            (Some(ch), _) => {
                if self.is_digit() {
                    Some(Ok(self.advance_number()))
                } else if self.is_id_letter() {
                    Some(Ok(self.advance_id_or_kw()))
                } else {
                    Some(Err(LexError::UnexpectedChar {
                        ch,
                        code: ch.into(),
                        src: self.named_source(),
                        span: (self.bytes..self.bytes).into(),
                    }))
                }
            }
            (_, _) => None,
        }
    }
}
