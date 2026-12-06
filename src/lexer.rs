use crate::ast::{FloatSuffix, IntSuffix};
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
    CharLit(u8),
    IntLit(u64, Option<IntSuffix>),
    FloatLit(f64, Option<FloatSuffix>),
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
    DotDotLt,
    DotDotEq,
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
    Bar,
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
                        let raw = scan_interp_expr(source, &mut i, open_pos, &mut newline_before)?;
                        i += 1;
                        if raw.trim().is_empty() {
                            return Err(Diagnostic::new(
                                "empty interpolation `{}` in string literal",
                                Span::new(open_pos, i),
                            ));
                        }
                        parts.push(StringPart::Expr {
                            src: raw,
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

        if b == b'\'' {
            i += 1;
            if i >= len {
                return Err(Diagnostic::new(
                    "unterminated character literal",
                    Span::new(start, i),
                ));
            }
            if bytes[i] == b'\'' {
                return Err(Diagnostic::new(
                    "empty character literal",
                    Span::new(start, i + 1),
                ));
            }
            let val = if bytes[i] == b'\\' {
                i += 1;
                if i >= len {
                    return Err(Diagnostic::new(
                        "unterminated escape sequence in character literal",
                        Span::new(start, i),
                    ));
                }
                let esc = bytes[i];
                i += 1;
                match esc {
                    b'n' => b'\n',
                    b't' => b'\t',
                    b'r' => b'\r',
                    b'0' => 0,
                    b'\\' => b'\\',
                    b'\'' => b'\'',
                    b'"' => b'"',
                    b'x' => {
                        if i + 2 > len {
                            return Err(Diagnostic::new(
                                "incomplete hex escape in character literal",
                                Span::new(i - 2, len),
                            ));
                        }
                        let hex = &source[i..i + 2];
                        let byte = u8::from_str_radix(hex, 16).map_err(|_| {
                            Diagnostic::new(
                                format!("invalid hex escape '\\x{}' in character literal", hex),
                                Span::new(i - 2, i + 2),
                            )
                        })?;
                        i += 2;
                        byte
                    }
                    other => {
                        return Err(Diagnostic::new(
                            format!("unknown escape sequence '\\{}' in character literal", other as char),
                            Span::new(i - 2, i),
                        ));
                    }
                }
            } else if bytes[i] == b'\n' || bytes[i] == b'\r' {
                return Err(Diagnostic::new(
                    "unterminated character literal",
                    Span::new(start, i),
                ));
            } else if bytes[i] >= 0x80 {
                let ch = source[i..].chars().next().unwrap();
                return Err(Diagnostic::new(
                    "character literal must be a single ASCII byte",
                    Span::new(start, i + ch.len_utf8()),
                ));
            } else {
                let v = bytes[i];
                i += 1;
                v
            };

            if i >= len || bytes[i] == b'\n' || bytes[i] == b'\r' {
                return Err(Diagnostic::new(
                    "unterminated character literal",
                    Span::new(start, i),
                ));
            }
            if bytes[i] != b'\'' {
                while i < len && bytes[i] != b'\'' && bytes[i] != b'\n' {
                    i += 1;
                }
                let end = if i < len && bytes[i] == b'\'' { i + 1 } else { i };
                return Err(Diagnostic::new(
                    "character literal may only contain a single ASCII byte",
                    Span::new(start, end),
                ));
            }
            i += 1;
            tokens.push(Token {
                kind: TokenKind::CharLit(val),
                span: Span::new(start, i),
                newline_before,
            });
            newline_before = false;
            continue;
        }

        if b.is_ascii_digit() {
            let (radix, digit_start) = if b == b'0' && i + 1 < len {
                match bytes[i + 1] {
                    b'x' | b'X' => {
                        i += 2;
                        while i < len && (bytes[i].is_ascii_hexdigit() || bytes[i] == b'_') {
                            i += 1;
                        }
                        (16u32, start + 2)
                    }
                    b'b' | b'B' => {
                        i += 2;
                        while i < len && (bytes[i] == b'0' || bytes[i] == b'1' || bytes[i] == b'_') {
                            i += 1;
                        }
                        (2u32, start + 2)
                    }
                    b'o' | b'O' => {
                        i += 2;
                        while i < len && ((b'0'..=b'7').contains(&bytes[i]) || bytes[i] == b'_') {
                            i += 1;
                        }
                        (8u32, start + 2)
                    }
                    _ => {
                        while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                            i += 1;
                        }
                        (10u32, start)
                    }
                }
            } else {
                while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                    i += 1;
                }
                (10u32, start)
            };

            let is_float = radix == 10
                && i + 1 < len
                && bytes[i] == b'.'
                && bytes[i + 1].is_ascii_digit();
            if is_float {
                i += 1;
                while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                    i += 1;
                }
                let raw = source[start..i].replace('_', "");
                let suffix = if i < len && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
                    let suf_start = i;
                    while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                        i += 1;
                    }
                    match &source[suf_start..i] {
                        "f32" => Some(FloatSuffix::F32),
                        "f64" => Some(FloatSuffix::F64),
                        other => {
                            return Err(Diagnostic::new(
                                format!("invalid float literal suffix `{}`", other),
                                Span::new(suf_start, i),
                            ));
                        }
                    }
                } else {
                    None
                };
                let val: f64 = raw.parse().map_err(|_| {
                    Diagnostic::new("invalid float literal", Span::new(start, i))
                })?;
                tokens.push(Token {
                    kind: TokenKind::FloatLit(val, suffix),
                    span: Span::new(start, i),
                    newline_before,
                });
            } else {
                let raw = source[digit_start..i].replace('_', "");
                if raw.is_empty() {
                    return Err(Diagnostic::new(
                        "invalid integer literal",
                        Span::new(start, i),
                    ));
                }
                let suffix = if i < len && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
                    let suf_start = i;
                    while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                        i += 1;
                    }
                    match &source[suf_start..i] {
                        "i8" => Some(IntSuffix::I8),
                        "i16" => Some(IntSuffix::I16),
                        "i32" => Some(IntSuffix::I32),
                        "i64" => Some(IntSuffix::I64),
                        "u8" => Some(IntSuffix::U8),
                        "u16" => Some(IntSuffix::U16),
                        "u32" => Some(IntSuffix::U32),
                        "u64" => Some(IntSuffix::U64),
                        other => {
                            return Err(Diagnostic::new(
                                format!("invalid integer literal suffix `{}`", other),
                                Span::new(suf_start, i),
                            ));
                        }
                    }
                } else {
                    None
                };
                let val = u64::from_str_radix(&raw, radix).map_err(|_| {
                    Diagnostic::new("integer literal out of range", Span::new(start, i))
                })?;
                tokens.push(Token {
                    kind: TokenKind::IntLit(val, suffix),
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

        let three = if i + 2 < len {
            Some(&bytes[i..i + 3])
        } else {
            None
        };
        let three_kind = match three {
            Some(b"..<") => Some(TokenKind::DotDotLt),
            Some(b"..=") => Some(TokenKind::DotDotEq),
            _ => None,
        };
        if let Some(kind) = three_kind {
            i += 3;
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
            b'|' => TokenKind::Bar,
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

fn scan_interp_expr(
    source: &str,
    i: &mut usize,
    open_pos: usize,
    newline_before: &mut bool,
) -> Result<String, Diagnostic> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut depth = 1usize;
    let mut out = String::new();
    while *i < len && depth > 0 {
        let b = bytes[*i];
        if b == b'"' {
            scan_nested_string(source, i, *i, &mut out, newline_before)?;
        } else if b == b'\\' && *i + 1 < len && bytes[*i + 1] == b'"' {
            scan_escaped_nested_string(source, i, *i, &mut out, newline_before)?;
        } else if b == b'\'' {
            out.push('\'');
            *i += 1;
            while *i < len {
                if bytes[*i] == b'\\' && *i + 1 < len {
                    let esc_ch = source[*i + 1..].chars().next().unwrap();
                    out.push('\\');
                    out.push(esc_ch);
                    *i += 1 + esc_ch.len_utf8();
                    continue;
                }
                let ch = source[*i..].chars().next().unwrap();
                out.push(ch);
                *i += ch.len_utf8();
                if ch == '\n' {
                    *newline_before = true;
                    break;
                }
                if ch == '\'' {
                    break;
                }
            }
        } else if b == b'{' {
            depth += 1;
            out.push('{');
            *i += 1;
        } else if b == b'}' {
            depth -= 1;
            if depth > 0 {
                out.push('}');
                *i += 1;
            }
        } else {
            let ch = source[*i..].chars().next().unwrap();
            if ch == '\n' {
                *newline_before = true;
            }
            out.push(ch);
            *i += ch.len_utf8();
        }
    }
    if depth > 0 {
        return Err(Diagnostic::new(
            "unterminated interpolation `{...}` in string literal",
            Span::new(open_pos, *i),
        ));
    }
    Ok(out)
}

fn scan_nested_string(
    source: &str,
    i: &mut usize,
    str_start: usize,
    out: &mut String,
    newline_before: &mut bool,
) -> Result<(), Diagnostic> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    out.push('"');
    *i += 1;
    while *i < len {
        let ch = source[*i..].chars().next().unwrap();
        if ch == '"' {
            out.push('"');
            *i += 1;
            return Ok(());
        } else if ch == '\\' {
            *i += 1;
            if *i >= len {
                return Err(Diagnostic::new(
                    "unterminated escape sequence in string literal",
                    Span::new(str_start, *i),
                ));
            }
            let esc = source[*i..].chars().next().unwrap();
            out.push('\\');
            out.push(esc);
            *i += esc.len_utf8();
        } else if ch == '{' {
            if *i + 1 < len && bytes[*i + 1] == b'{' {
                out.push_str("{{");
                *i += 2;
            } else {
                out.push('{');
                let open = *i;
                *i += 1;
                let inner = scan_interp_expr(source, i, open, newline_before)?;
                out.push_str(&inner);
                out.push('}');
                *i += 1;
            }
        } else if ch == '}' && *i + 1 < len && bytes[*i + 1] == b'}' {
            out.push_str("}}");
            *i += 2;
        } else {
            if ch == '\n' {
                *newline_before = true;
            }
            out.push(ch);
            *i += ch.len_utf8();
        }
    }
    Ok(())
}

fn scan_escaped_nested_string(
    source: &str,
    i: &mut usize,
    str_start: usize,
    out: &mut String,
    newline_before: &mut bool,
) -> Result<(), Diagnostic> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    out.push('"');
    *i += 2;
    while *i < len {
        let ch = source[*i..].chars().next().unwrap();
        if ch == '"' {
            return Err(Diagnostic::new(
                "unterminated string literal in interpolation",
                Span::new(str_start, *i),
            ));
        } else if ch == '\\' {
            if *i + 1 >= len {
                return Err(Diagnostic::new(
                    "unterminated string literal in interpolation",
                    Span::new(str_start, *i + 1),
                ));
            }
            if bytes[*i + 1] == b'"' {
                out.push('"');
                *i += 2;
                return Ok(());
            }
            let esc = source[*i + 1..].chars().next().unwrap();
            out.push('\\');
            out.push(esc);
            *i += 1 + esc.len_utf8();
        } else if ch == '{' {
            if *i + 1 < len && bytes[*i + 1] == b'{' {
                out.push_str("{{");
                *i += 2;
            } else {
                out.push('{');
                let open = *i;
                *i += 1;
                let inner = scan_interp_expr(source, i, open, newline_before)?;
                out.push_str(&inner);
                out.push('}');
                *i += 1;
            }
        } else if ch == '}' && *i + 1 < len && bytes[*i + 1] == b'}' {
            out.push_str("}}");
            *i += 2;
        } else {
            if ch == '\n' {
                *newline_before = true;
            }
            out.push(ch);
            *i += ch.len_utf8();
        }
    }
    let _ = str_start;
    Ok(())
}
