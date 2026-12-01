use crate::span::{Diagnostic, Span};

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Pub,
    Fn,
    Type,
    Const,
    Import,
    Let,
    Mut,
    Case,
    If,
    Else,
    While,
    For,
    In,
    Defer,
    Break,
    Continue,
    Return,
    Spawn,
    True,
    False,
    Nil,

    Ident(String),
    UpperIdent(String),
    IntLit(i64),
    FloatLit(f64),
    StringLit(String),
    StringInterp(Vec<StringPart>),

    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Colon,
    Semicolon,
    Dot,
    DotDot,
    Arrow,
    Pipe,
    Concat,
    EqEq,
    NotEq,
    LtEq,
    GtEq,
    Lt,
    Gt,
    AndAnd,
    OrOr,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    Question,
    Amp,
    Eq,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,

    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StringPart {
    Lit(String),
    Expr { src: String, offset: usize },
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
    pub newline_before: bool,
}

pub fn lex(source: &str) -> Result<Vec<Token>, Diagnostic> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut tokens = Vec::new();
    let mut newline_before = false;

    while i < len {
        let b = bytes[i];

        if b == b' ' || b == b'\t' || b == b'\r' {
            i += 1;
            continue;
        }
        if b == b'\n' {
            newline_before = true;
            i += 1;
            continue;
        }

        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }

        let start = i;

        if b == b'"' {
            i += 1;
            let mut s = String::new();
            let mut parts: Vec<StringPart> = Vec::new();
            let mut has_interp = false;
            let mut closed = false;
            while i < len {
                let ch = source[i..].chars().next().unwrap();
                if ch == '"' {
                    i += 1;
                    closed = true;
                    break;
                } else if ch == '\\' {
                    i += 1;
                    if i >= len {
                        return Err(Diagnostic::new(
                            "unterminated escape sequence in string literal",
                            Span::new(start, i),
                        ));
                    }
                    let esc = bytes[i];
                    i += 1;
                    match esc {
                        b'n' => s.push('\n'),
                        b't' => s.push('\t'),
                        b'r' => s.push('\r'),
                        b'\\' => s.push('\\'),
                        b'"' => s.push('"'),
                        b'{' => s.push('{'),
                        b'}' => s.push('}'),
                        other => {
                            return Err(Diagnostic::new(
                                format!("unknown escape sequence '\\{}'", other as char),
                                Span::new(i - 2, i),
                            ));
                        }
                    }
                } else if ch == '{' {
                    if i + 1 < len && bytes[i + 1] == b'{' {
                        s.push('{');
                        i += 2;
                    } else {
                        has_interp = true;
                        if !s.is_empty() {
                            parts.push(StringPart::Lit(std::mem::take(&mut s)));
                        }
                        let open_pos = i;
                        i += 1;
                        let expr_start = i;
                        let mut depth = 1usize;
                        let mut in_str = false;
                        while i < len && depth > 0 {
                            let b_inner = bytes[i];
                            if in_str {
                                if b_inner == b'\\' && i + 1 < len {
                                    i += 2;
                                    continue;
                                }
                                if b_inner == b'"' {
                                    in_str = false;
                                }
                                i += 1;
                            } else if b_inner == b'"' {
                                in_str = true;
                                i += 1;
                            } else if b_inner == b'{' {
                                depth += 1;
                                i += 1;
                            } else if b_inner == b'}' {
                                depth -= 1;
                                if depth > 0 {
                                    i += 1;
                                }
                            } else {
                                if b_inner == b'\n' {
                                    newline_before = true;
                                }
                                i += 1;
                            }
                        }
                        if depth > 0 {
                            return Err(Diagnostic::new(
                                "unterminated interpolation `{...}` in string literal",
                                Span::new(open_pos, i),
                            ));
                        }
                        let raw = &source[expr_start..i];
                        i += 1;
                        if raw.trim().is_empty() {
                            return Err(Diagnostic::new(
                                "empty interpolation `{}` in string literal",
                                Span::new(open_pos, i),
                            ));
                        }
                        parts.push(StringPart::Expr {
                            src: raw.to_string(),
                            offset: expr_start,
                        });
                    }
                } else if ch == '}' {
                    if i + 1 < len && bytes[i + 1] == b'}' {
                        s.push('}');
                        i += 2;
                    } else {
                        return Err(Diagnostic::new(
                            "unmatched `}` in string literal; escape with `}}` or `\\}`",
                            Span::new(i, i + 1),
                        ));
                    }
                } else {
                    if ch == '\n' {
                        newline_before = true;
                    }
                    s.push(ch);
                    i += ch.len_utf8();
                }
            }
            if !closed {
                return Err(Diagnostic::new(
                    "unterminated string literal",
                    Span::new(start, i),
                ));
            }
            let kind = if has_interp {
                if !s.is_empty() {
                    parts.push(StringPart::Lit(s));
                }
                TokenKind::StringInterp(parts)
            } else {
                TokenKind::StringLit(s)
            };
            tokens.push(Token {
                kind,
                span: Span::new(start, i),
                newline_before,
            });
            newline_before = false;
            continue;
        }

        if b.is_ascii_digit() {
            while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                i += 1;
            }
            let is_float =
                i + 1 < len && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit();
            if is_float {
                i += 1;
                while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                    i += 1;
                }
                let raw = source[start..i].replace('_', "");
                let val: f64 = raw.parse().map_err(|_| {
                    Diagnostic::new("invalid float literal", Span::new(start, i))
                })?;
                tokens.push(Token {
                    kind: TokenKind::FloatLit(val),
                    span: Span::new(start, i),
                    newline_before,
                });
            } else {
                let raw = source[start..i].replace('_', "");
                let val: i64 = raw.parse().map_err(|_| {
                    Diagnostic::new("invalid integer literal", Span::new(start, i))
                })?;
                tokens.push(Token {
                    kind: TokenKind::IntLit(val),
                    span: Span::new(start, i),
                    newline_before,
                });
            }
            newline_before = false;
            continue;
        }

        if b.is_ascii_alphabetic() || b == b'_' {
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let text = &source[start..i];
            let kind = match text {
                "pub" => TokenKind::Pub,
                "fn" => TokenKind::Fn,
                "type" => TokenKind::Type,
                "const" => TokenKind::Const,
                "import" => TokenKind::Import,
                "let" => TokenKind::Let,
                "mut" => TokenKind::Mut,
                "case" => TokenKind::Case,
                "if" => TokenKind::If,
                "else" => TokenKind::Else,
                "while" => TokenKind::While,
                "for" => TokenKind::For,
                "in" => TokenKind::In,
                "defer" => TokenKind::Defer,
                "break" => TokenKind::Break,
                "continue" => TokenKind::Continue,
                "return" => TokenKind::Return,
                "spawn" => TokenKind::Spawn,
                "True" => TokenKind::True,
                "False" => TokenKind::False,
                "Nil" => TokenKind::Nil,
                _ if text.as_bytes()[0].is_ascii_uppercase() => {
                    TokenKind::UpperIdent(text.to_string())
                }
                _ => TokenKind::Ident(text.to_string()),
            };
            tokens.push(Token {
                kind,
                span: Span::new(start, i),
                newline_before,
            });
            newline_before = false;
            continue;
        }

        let two = if i + 1 < len {
            Some(&bytes[i..i + 2])
        } else {
            None
        };
        let two_kind = match two {
            Some(b"..") => Some(TokenKind::DotDot),
            Some(b"->") => Some(TokenKind::Arrow),
            Some(b"|>") => Some(TokenKind::Pipe),
            Some(b"<>") => Some(TokenKind::Concat),
            Some(b"==") => Some(TokenKind::EqEq),
            Some(b"!=") => Some(TokenKind::NotEq),
            Some(b"<=") => Some(TokenKind::LtEq),
            Some(b">=") => Some(TokenKind::GtEq),
            Some(b"&&") => Some(TokenKind::AndAnd),
            Some(b"||") => Some(TokenKind::OrOr),
            Some(b"+=") => Some(TokenKind::PlusEq),
            Some(b"-=") => Some(TokenKind::MinusEq),
            Some(b"*=") => Some(TokenKind::StarEq),
            Some(b"/=") => Some(TokenKind::SlashEq),
            Some(b"%=") => Some(TokenKind::PercentEq),
            _ => None,
        };
        if let Some(kind) = two_kind {
            i += 2;
            tokens.push(Token {
                kind,
                span: Span::new(start, i),
                newline_before,
            });
            newline_before = false;
            continue;
        }

        let one_kind = match b {
            b'(' => TokenKind::LParen,
            b')' => TokenKind::RParen,
            b'{' => TokenKind::LBrace,
            b'}' => TokenKind::RBrace,
            b'[' => TokenKind::LBracket,
            b']' => TokenKind::RBracket,
            b',' => TokenKind::Comma,
            b':' => TokenKind::Colon,
            b';' => TokenKind::Semicolon,
            b'.' => TokenKind::Dot,
            b'<' => TokenKind::Lt,
            b'>' => TokenKind::Gt,
            b'+' => TokenKind::Plus,
            b'-' => TokenKind::Minus,
            b'*' => TokenKind::Star,
            b'/' => TokenKind::Slash,
            b'%' => TokenKind::Percent,
            b'!' => TokenKind::Bang,
            b'?' => TokenKind::Question,
            b'&' => TokenKind::Amp,
            b'=' => TokenKind::Eq,
            other => {
                return Err(Diagnostic::new(
                    format!("unexpected character '{}'", other as char),
                    Span::new(start, start + 1),
                ));
            }
        };
        i += 1;
        tokens.push(Token {
            kind: one_kind,
            span: Span::new(start, i),
            newline_before,
        });
        newline_before = false;
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        span: Span::new(len, len),
        newline_before,
    });
    Ok(tokens)
}
