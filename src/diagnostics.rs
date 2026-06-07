use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

    pub fn range(self) -> Range<usize> {
        self.start..self.end
    }
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub kind: DiagnosticKind,
    pub message: String,
    pub span: Span,
    pub help: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticKind {
    Error,
    #[allow(dead_code)]
    Warning,
}

impl Diagnostic {
    pub fn error(message: impl Into<String>, span: Span) -> Self {
        Self {
            kind: DiagnosticKind::Error,
            message: message.into(),
            span,
            help: None,
        }
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }
}

fn line_col(source: &str, byte_offset: usize) -> (usize, usize) {
    let mut line = 1;
    let mut col = 1;
    for (i, c) in source.char_indices() {
        if i >= byte_offset {
            break;
        }
        if c == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

pub fn render_diagnostics(source: &str, filename: &str, diagnostics: &[Diagnostic]) {
    use ariadne::{Color, Label, Report, ReportKind, Source};

    for diag in diagnostics {
        let kind = match diag.kind {
            DiagnosticKind::Error => ReportKind::Error,
            DiagnosticKind::Warning => ReportKind::Warning,
        };

        let mut builder = Report::build(kind, filename, diag.span.start)
            .with_message(&diag.message)
            .with_label(
                Label::new((filename, diag.span.range()))
                    .with_message(&diag.message)
                    .with_color(Color::Red),
            );

        if let Some(help) = &diag.help {
            builder = builder.with_help(help.as_str());
        }

        builder
            .finish()
            .eprint((filename, Source::from(source)))
            .unwrap();
    }
}

pub fn render_diagnostics_simple(source: &str, filename: &str, diagnostics: &[Diagnostic]) {
    for diag in diagnostics {
        let prefix = match diag.kind {
            DiagnosticKind::Error => "error",
            DiagnosticKind::Warning => "warning",
        };

        let (line, col) = line_col(source, diag.span.start);

        eprintln!("{prefix}: {}", diag.message);
        eprintln!("  --> {filename}:{line}:{col}");

        if let Some(source_line) = source.lines().nth(line - 1) {
            let underline_len = (diag.span.end - diag.span.start).max(1);
            eprintln!("   |");
            eprintln!("{line:4} | {source_line}");
            eprintln!(
                "     | {}{}",
                " ".repeat(col - 1),
                "^".repeat(underline_len.min(source_line.len()))
            );
        }

        if let Some(help) = &diag.help {
            eprintln!("   = help: {help}");
        }
        eprintln!();
    }
}
