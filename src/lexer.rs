use crate::diagnostics::Span;

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    // Keywords
    Const,
    Let,
    Fn,
    Priv,
    If,
    Else,
    Lazy,
    Raw,
    Import,
    True,
    False,

    // Literals
    Int(i64),
    Str(String),

    // Identifiers (may be dotted: d.name, cfg.basedir)
    Ident(String),

    // Punctuation
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Colon,
    Semi,
    Dot,
    Arrow,
    Pipe,
    Hash,
    Eq,

    // Operators
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    EqEq,
    BangEq,
    Lt,
    Gt,
    LtEq,
    GtEq,
    AmpAmp,
    PipePipe,
    Bang,

    Eof,
}

impl std::fmt::Display for TokenKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TokenKind::Const => write!(f, "const"),
            TokenKind::Let => write!(f, "let"),
            TokenKind::Fn => write!(f, "fn"),
            TokenKind::Priv => write!(f, "priv"),
            TokenKind::If => write!(f, "if"),
            TokenKind::Else => write!(f, "else"),
            TokenKind::Lazy => write!(f, "lazy"),
            TokenKind::Raw => write!(f, "raw"),
            TokenKind::Import => write!(f, "import"),
            TokenKind::True => write!(f, "true"),
            TokenKind::False => write!(f, "false"),
            TokenKind::Int(n) => write!(f, "{n}"),
            TokenKind::Str(s) => write!(f, "\"{s}\""),
            TokenKind::Ident(s) => write!(f, "{s}"),
            TokenKind::LParen => write!(f, "("),
            TokenKind::RParen => write!(f, ")"),
            TokenKind::LBrace => write!(f, "{{"),
            TokenKind::RBrace => write!(f, "}}"),
            TokenKind::LBracket => write!(f, "["),
            TokenKind::RBracket => write!(f, "]"),
            TokenKind::Comma => write!(f, ","),
            TokenKind::Colon => write!(f, ":"),
            TokenKind::Semi => write!(f, ";"),
            TokenKind::Dot => write!(f, "."),
            TokenKind::Arrow => write!(f, "->"),
            TokenKind::Pipe => write!(f, "|"),
            TokenKind::Hash => write!(f, "#"),
            TokenKind::Eq => write!(f, "="),
            TokenKind::Plus => write!(f, "+"),
            TokenKind::Minus => write!(f, "-"),
            TokenKind::Star => write!(f, "*"),
            TokenKind::Slash => write!(f, "/"),
            TokenKind::Percent => write!(f, "%"),
            TokenKind::EqEq => write!(f, "=="),
            TokenKind::BangEq => write!(f, "!="),
            TokenKind::Lt => write!(f, "<"),
            TokenKind::Gt => write!(f, ">"),
            TokenKind::LtEq => write!(f, "<="),
            TokenKind::GtEq => write!(f, ">="),
            TokenKind::AmpAmp => write!(f, "&&"),
            TokenKind::PipePipe => write!(f, "||"),
            TokenKind::Bang => write!(f, "!"),
            TokenKind::Eof => write!(f, "EOF"),
        }
    }
}

pub struct Lexer<'a> {
    source: &'a str,
    pos: usize,
    diagnostics: Vec<crate::diagnostics::Diagnostic>,
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a str) -> Self {
        Self {
            source,
            pos: 0,
            diagnostics: Vec::new(),
        }
    }

    pub fn lex(mut self) -> (Vec<Token>, Vec<crate::diagnostics::Diagnostic>) {
        let mut tokens = Vec::new();
        loop {
            let tok = self.next_token();
            let is_eof = tok.kind == TokenKind::Eof;
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        (tokens, self.diagnostics)
    }

    fn peek(&self) -> Option<u8> {
        self.source.as_bytes().get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<u8> {
        self.source.as_bytes().get(self.pos + offset).copied()
    }

    fn advance(&mut self) -> u8 {
        let b = self.source.as_bytes()[self.pos];
        self.pos += 1;
        b
    }

    fn at_end(&self) -> bool {
        self.pos >= self.source.len()
    }

    fn skip_whitespace_and_comments(&mut self) {
        loop {
            // Skip whitespace
            while let Some(b) = self.peek() {
                if b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' {
                    self.advance();
                } else {
                    break;
                }
            }
            // Skip line comments
            if self.peek() == Some(b'/') && self.peek_at(1) == Some(b'/') {
                while let Some(b) = self.peek() {
                    if b == b'\n' {
                        break;
                    }
                    self.advance();
                }
            } else {
                break;
            }
        }
    }

    fn next_token(&mut self) -> Token {
        self.skip_whitespace_and_comments();
        if self.at_end() {
            return Token {
                kind: TokenKind::Eof,
                span: Span::new(self.pos, self.pos),
            };
        }

        let start = self.pos;
        let b = self.advance();

        let kind = match b {
            b'(' => TokenKind::LParen,
            b')' => TokenKind::RParen,
            b'{' => TokenKind::LBrace,
            b'}' => TokenKind::RBrace,
            b'[' => TokenKind::LBracket,
            b']' => TokenKind::RBracket,
            b',' => TokenKind::Comma,
            b':' => TokenKind::Colon,
            b';' => TokenKind::Semi,
            b'.' => TokenKind::Dot,
            b'+' => TokenKind::Plus,
            b'*' => TokenKind::Star,
            b'%' => TokenKind::Percent,

            b'-' => {
                if self.peek() == Some(b'>') {
                    self.advance();
                    TokenKind::Arrow
                } else {
                    TokenKind::Minus
                }
            }

            b'/' => TokenKind::Slash,

            b'=' => {
                if self.peek() == Some(b'=') {
                    self.advance();
                    TokenKind::EqEq
                } else {
                    TokenKind::Eq
                }
            }

            b'!' => {
                if self.peek() == Some(b'=') {
                    self.advance();
                    TokenKind::BangEq
                } else {
                    TokenKind::Bang
                }
            }

            b'<' => {
                if self.peek() == Some(b'=') {
                    self.advance();
                    TokenKind::LtEq
                } else {
                    TokenKind::Lt
                }
            }

            b'>' => {
                if self.peek() == Some(b'=') {
                    self.advance();
                    TokenKind::GtEq
                } else {
                    TokenKind::Gt
                }
            }

            b'&' => {
                if self.peek() == Some(b'&') {
                    self.advance();
                    TokenKind::AmpAmp
                } else {
                    self.diagnostics.push(crate::diagnostics::Diagnostic::error(
                        "expected `&&`",
                        Span::new(start, self.pos),
                    ));
                    TokenKind::AmpAmp // error recovery: treat as &&
                }
            }

            b'|' => {
                if self.peek() == Some(b'|') {
                    self.advance();
                    TokenKind::PipePipe
                } else {
                    TokenKind::Pipe
                }
            }

            b'#' => TokenKind::Hash,

            b'"' => return self.lex_string(start),

            b'0'..=b'9' => return self.lex_number(start),

            b'a'..=b'z' | b'A'..=b'Z' | b'_' => return self.lex_ident(start),

            other => {
                self.diagnostics.push(crate::diagnostics::Diagnostic::error(
                    format!("unexpected character: `{}`", other as char),
                    Span::new(start, self.pos),
                ));
                return self.next_token(); // skip and try again
            }
        };

        Token {
            kind,
            span: Span::new(start, self.pos),
        }
    }

    fn lex_string(&mut self, start: usize) -> Token {
        let mut s = String::new();
        loop {
            match self.peek() {
                None => {
                    self.diagnostics.push(crate::diagnostics::Diagnostic::error(
                        "unterminated string literal",
                        Span::new(start, self.pos),
                    ));
                    break;
                }
                Some(b'"') => {
                    self.advance();
                    break;
                }
                Some(b'\\') => {
                    self.advance();
                    match self.peek() {
                        Some(b'\\') => {
                            self.advance();
                            s.push('\\');
                        }
                        Some(b'"') => {
                            self.advance();
                            s.push('"');
                        }
                        Some(b'n') => {
                            self.advance();
                            s.push('\n');
                        }
                        Some(b't') => {
                            self.advance();
                            s.push('\t');
                        }
                        Some(other) => {
                            self.advance();
                            s.push('\\');
                            s.push(other as char);
                        }
                        None => {
                            self.diagnostics.push(crate::diagnostics::Diagnostic::error(
                                "unterminated escape sequence",
                                Span::new(start, self.pos),
                            ));
                            break;
                        }
                    }
                }
                Some(b) => {
                    self.advance();
                    s.push(b as char);
                }
            }
        }
        Token {
            kind: TokenKind::Str(s),
            span: Span::new(start, self.pos),
        }
    }

    fn lex_number(&mut self, start: usize) -> Token {
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() {
                self.advance();
            } else {
                break;
            }
        }
        let text = &self.source[start..self.pos];
        let n: i64 = text.parse().unwrap_or_else(|_| {
            self.diagnostics.push(crate::diagnostics::Diagnostic::error(
                format!("invalid integer literal: {text}"),
                Span::new(start, self.pos),
            ));
            0
        });
        Token {
            kind: TokenKind::Int(n),
            span: Span::new(start, self.pos),
        }
    }

    fn lex_ident(&mut self, start: usize) -> Token {
        // Consume first segment: [a-zA-Z_][a-zA-Z0-9_]*
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || b == b'_' {
                self.advance();
            } else {
                break;
            }
        }

        // Check if first segment is a keyword — if so, don't consume dots
        let first_segment = &self.source[start..self.pos];
        if let Some(kw) = keyword(first_segment) {
            return Token {
                kind: kw,
                span: Span::new(start, self.pos),
            };
        }

        // Not a keyword — consume additional dotted segments
        while self.peek() == Some(b'.') {
            if let Some(next) = self.peek_at(1) {
                if next.is_ascii_alphabetic() || next == b'_' {
                    self.advance(); // consume '.'
                    while let Some(b) = self.peek() {
                        if b.is_ascii_alphanumeric() || b == b'_' {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                } else {
                    break;
                }
            } else {
                break;
            }
        }

        let text = &self.source[start..self.pos];
        Token {
            kind: TokenKind::Ident(text.to_string()),
            span: Span::new(start, self.pos),
        }
    }
}

fn keyword(text: &str) -> Option<TokenKind> {
    match text {
        "const" => Some(TokenKind::Const),
        "let" => Some(TokenKind::Let),
        "fn" => Some(TokenKind::Fn),
        "priv" => Some(TokenKind::Priv),
        "if" => Some(TokenKind::If),
        "else" => Some(TokenKind::Else),
        "lazy" => Some(TokenKind::Lazy),
        "raw" => Some(TokenKind::Raw),
        "import" => Some(TokenKind::Import),
        "true" => Some(TokenKind::True),
        "false" => Some(TokenKind::False),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lex_basic_tokens() {
        let src = r#"const let fn priv if else true false"#;
        let (tokens, diags) = Lexer::new(src).lex();
        assert!(diags.is_empty());
        assert_eq!(tokens.len(), 9); // 8 keywords + EOF
        assert_eq!(tokens[0].kind, TokenKind::Const);
        assert_eq!(tokens[7].kind, TokenKind::False);
    }

    #[test]
    fn lex_dotted_ident() {
        let src = "d.name cfg.basedir event.download.finished";
        let (tokens, diags) = Lexer::new(src).lex();
        assert!(diags.is_empty());
        assert_eq!(tokens[0].kind, TokenKind::Ident("d.name".into()));
        assert_eq!(tokens[1].kind, TokenKind::Ident("cfg.basedir".into()));
        assert_eq!(
            tokens[2].kind,
            TokenKind::Ident("event.download.finished".into())
        );
    }

    #[test]
    fn lex_operators() {
        let src = "+ - * / % == != < > <= >= && || !";
        let (tokens, diags) = Lexer::new(src).lex();
        assert!(diags.is_empty());
        assert_eq!(tokens[0].kind, TokenKind::Plus);
        assert_eq!(tokens[4].kind, TokenKind::Percent);
        assert_eq!(tokens[5].kind, TokenKind::EqEq);
        assert_eq!(tokens[6].kind, TokenKind::BangEq);
        assert_eq!(tokens[11].kind, TokenKind::AmpAmp);
        assert_eq!(tokens[12].kind, TokenKind::PipePipe);
        assert_eq!(tokens[13].kind, TokenKind::Bang);
    }

    #[test]
    fn lex_string_literal() {
        let src = r#""hello world""#;
        let (tokens, diags) = Lexer::new(src).lex();
        assert!(diags.is_empty());
        assert_eq!(tokens[0].kind, TokenKind::Str("hello world".into()));
    }

    #[test]
    fn lex_int_literal() {
        let src = "42 0 12345";
        let (tokens, diags) = Lexer::new(src).lex();
        assert!(diags.is_empty());
        assert_eq!(tokens[0].kind, TokenKind::Int(42));
        assert_eq!(tokens[1].kind, TokenKind::Int(0));
        assert_eq!(tokens[2].kind, TokenKind::Int(12345));
    }

    #[test]
    fn lex_comment() {
        let src = "const // this is a comment\nlet";
        let (tokens, diags) = Lexer::new(src).lex();
        assert!(diags.is_empty());
        assert_eq!(tokens[0].kind, TokenKind::Const);
        assert_eq!(tokens[1].kind, TokenKind::Let);
    }

    #[test]
    fn lex_arrow_and_pipe() {
        let src = "-> | ||";
        let (tokens, diags) = Lexer::new(src).lex();
        assert!(diags.is_empty());
        assert_eq!(tokens[0].kind, TokenKind::Arrow);
        assert_eq!(tokens[1].kind, TokenKind::Pipe);
        assert_eq!(tokens[2].kind, TokenKind::PipePipe);
    }

    #[test]
    fn lex_postfix_dot_vs_glued_ident() {
        // `dl.files` glues into one Ident; the `.each` after `)` is a Dot.
        let src = "dl.files().each";
        let (tokens, diags) = Lexer::new(src).lex();
        assert!(diags.is_empty());
        assert_eq!(tokens[0].kind, TokenKind::Ident("dl.files".to_string()));
        assert_eq!(tokens[1].kind, TokenKind::LParen);
        assert_eq!(tokens[2].kind, TokenKind::RParen);
        assert_eq!(tokens[3].kind, TokenKind::Dot);
        assert_eq!(tokens[4].kind, TokenKind::Ident("each".to_string()));
    }

    #[test]
    fn lex_full_declaration() {
        let src = r#"priv const cfg.basedir: string = cat("/home/user/rtorrent/");"#;
        let (tokens, diags) = Lexer::new(src).lex();
        assert!(diags.is_empty());
        assert_eq!(tokens[0].kind, TokenKind::Priv);
        assert_eq!(tokens[1].kind, TokenKind::Const);
        assert_eq!(tokens[2].kind, TokenKind::Ident("cfg.basedir".into()));
        assert_eq!(tokens[3].kind, TokenKind::Colon);
        assert_eq!(tokens[4].kind, TokenKind::Ident("string".into()));
        assert_eq!(tokens[5].kind, TokenKind::Eq);
        assert_eq!(tokens[6].kind, TokenKind::Ident("cat".into()));
        assert_eq!(tokens[7].kind, TokenKind::LParen);
        assert_eq!(
            tokens[8].kind,
            TokenKind::Str("/home/user/rtorrent/".into())
        );
        assert_eq!(tokens[9].kind, TokenKind::RParen);
        assert_eq!(tokens[10].kind, TokenKind::Semi);
    }
}
