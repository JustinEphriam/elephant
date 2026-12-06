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
    pub notes: Vec<(String, Span)>,
    pub helps: Vec<String>,
}

impl Diagnostic {
    pub fn new(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            span,
            notes: Vec::new(),
            helps: Vec::new(),
        }
    }

    pub fn with_note(mut self, note: impl Into<String>, span: Span) -> Self {
        self.notes.push((note.into(), span));
        self
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.helps.push(help.into());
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

fn caret_underline(source: &str, span: Span, col: usize, line_str_len: usize) -> (String, String) {
    let clamped_start = span.start.min(source.len());
    let line_start = source[..clamped_start]
        .rfind('\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let span_end_in_line = span
        .end
        .min(line_start + line_str_len)
        .max(clamped_start);
    let caret_len = source[clamped_start..span_end_in_line]
        .chars()
        .count()
        .max(1);
    (
        " ".repeat(col.saturating_sub(1)),
        "^".repeat(caret_len),
    )
}

pub fn format_note(source: &str, filename: &str, note_msg: &str, note_span: Span) -> String {
    let (nline, ncol, nline_str) = line_col(source, note_span.start);
    let nline_num = nline.to_string();
    let npad = " ".repeat(nline_num.len());
    let (nspaces, ncarets) = caret_underline(source, note_span, ncol, nline_str.len());
    format!(
        "note: {}\n  --> {}:{}:{}\n   {} | {}\n   {} | {}{}\n",
        note_msg, filename, nline, ncol, nline_num, nline_str, npad, nspaces, ncarets
    )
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

    let (spaces, carets) = caret_underline(source, diag.span, col, line_str.len());
    out.push_str(&format!("   {} | {}{}\n", pad, spaces, carets));

    for (note_msg, note_span) in &diag.notes {
        out.push_str(&format_note(source, filename, note_msg, *note_span));
    }

    for help_msg in &diag.helps {
        out.push_str(&format!("help: {}\n", help_msg));
    }

    out
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let n = b_chars.len();
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0usize; n + 1];
    for (i, &ac) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &bc) in b_chars.iter().enumerate() {
            let cost = if ac == bc { 0 } else { 1 };
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n]
}

pub fn suggest_closest<'a>(
    name: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let name_len = name.chars().count();
    if name_len <= 1 {
        return None;
    }
    let max_dist = if name_len <= 2 { 1 } else { 2 };
    let mut best: Option<(usize, &'a str)> = None;
    for cand in candidates {
        let dist = levenshtein(name, cand);
        if dist == 0 || dist > max_dist || dist >= name_len {
            continue;
        }
        match best {
            Some((best_dist, best_cand)) if (dist, cand) >= (best_dist, best_cand) => {}
            _ => best = Some((dist, cand)),
        }
    }
    best.map(|(_, cand)| cand)
}
