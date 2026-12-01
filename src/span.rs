use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    pub fn merge(self, other: Span) -> Span {
        Span {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub message: String,
    pub span: Span,
    pub note: Option<(String, Span)>,
}

impl Diagnostic {
    pub fn new(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            span,
            note: None,
        }
    }

    pub fn with_note(mut self, note: impl Into<String>, span: Span) -> Self {
        self.note = Some((note.into(), span));
        self
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

fn line_col(source: &str, offset: usize) -> (usize, usize, &str) {
    let clamped = offset.min(source.len());
    let before = &source[..clamped];
    let line_idx = before.bytes().filter(|&b| b == b'\n').count();
    let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_end = source[line_start..]
        .find('\n')
        .map(|i| line_start + i)
        .unwrap_or(source.len());
    let col = source[line_start..clamped].chars().count() + 1;
    (line_idx + 1, col, &source[line_start..line_end])
}

pub fn format_diagnostic(source: &str, filename: &str, diag: &Diagnostic) -> String {
    let mut out = String::new();
    let (line, col, line_str) = line_col(source, diag.span.start);
    let line_num = line.to_string();
    let pad = " ".repeat(line_num.len());

    out.push_str(&format!("error: {}\n", diag.message));
    out.push_str(&format!("  --> {}:{}:{}\n", filename, line, col));
    out.push_str(&format!("   {} |\n", pad));
    out.push_str(&format!("   {} | {}\n", line_num, line_str));

    let line_start = source[..diag.span.start.min(source.len())]
        .rfind('\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let span_end_in_line = diag
        .span
        .end
        .min(line_start + line_str.len())
        .max(diag.span.start);
    let caret_len = source[diag.span.start.min(source.len())..span_end_in_line]
        .chars()
        .count()
        .max(1);
    let spaces = " ".repeat(col.saturating_sub(1));
    let carets = "^".repeat(caret_len);
    out.push_str(&format!("   {} | {}{}\n", pad, spaces, carets));

    if let Some((note_msg, note_span)) = &diag.note {
        let (nline, ncol, nline_str) = line_col(source, note_span.start);
        let nline_num = nline.to_string();
        let npad = " ".repeat(nline_num.len());
        out.push_str(&format!("note: {}\n", note_msg));
        out.push_str(&format!("  --> {}:{}:{}\n", filename, nline, ncol));
        out.push_str(&format!("   {} | {}\n", npad, nline_str));
        let nspaces = " ".repeat(ncol.saturating_sub(1));
        out.push_str(&format!("   {} | {}^\n", npad, nspaces));
    }

    out
}
