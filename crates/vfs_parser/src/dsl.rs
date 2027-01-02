//! Минимальный Zero-Panic парсер и lossless-форматтер для `.dsl`-файлов контента.
//!
//! Без `f32`/`f64`: все дробные числа разбираются напрямую в `core_sim::Fixed64`
//! (`SCALE = 10_000`) в целочисленной арифметике `i128`.

use crate::diagnostics::DiagnosticReport;
use core::fmt;
use core_sim::Fixed64;
use serde::Serialize;
use std::path::Path;

/// 1-based позиция в исходном `.dsl`-файле.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Span {
    pub line: usize,
    pub column: usize,
}

/// Ошибка разбора десятичной строки в `Fixed64` без использования `f32`/`f64`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixedParseError {
    Empty,
    InvalidSyntax,
    TooManyDecimals,
    Overflow,
}

impl fmt::Display for FixedParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "empty fixed64 literal"),
            Self::InvalidSyntax => write!(f, "invalid fixed64 literal syntax"),
            Self::TooManyDecimals => write!(f, "fixed64 supports at most 4 decimal places"),
            Self::Overflow => write!(f, "fixed64 value overflows i64 range"),
        }
    }
}

/// Разбирает строковый десятичный литерал в `Fixed64` (`SCALE = 10_000`) строго без `float`.
///
/// Поддерживает знак `-`/`+`, целые числа (`"42"`) и дробные с 1..=4 знаками после точки (`"-1.2500"`).
/// Отклоняет `>4` дробных знаков, пустые части около точки и переполнение `i64`.
pub fn parse_fixed64(text: &str) -> Result<Fixed64, FixedParseError> {
    if text.is_empty() {
        return Err(FixedParseError::Empty);
    }

    let bytes = text.as_bytes();
    let (negative, rest) = match bytes.first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        Some(_) => (false, text),
        None => return Err(FixedParseError::Empty),
    };

    if rest.is_empty() {
        return Err(FixedParseError::InvalidSyntax);
    }

    let mut parts = rest.split('.');
    let int_part = parts.next().unwrap_or("");
    let frac_part = parts.next();
    if parts.next().is_some() {
        return Err(FixedParseError::InvalidSyntax);
    }

    if int_part.is_empty() || !int_part.bytes().all(|b| b.is_ascii_digit()) {
        return Err(FixedParseError::InvalidSyntax);
    }

    let mut int_val: i128 = 0;
    for b in int_part.bytes() {
        let digit = (b - b'0') as i128;
        int_val = int_val
            .checked_mul(10)
            .and_then(|v| v.checked_add(digit))
            .ok_or(FixedParseError::Overflow)?;
    }

    let mut frac_val: i128 = 0;
    if let Some(frac) = frac_part {
        if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return Err(FixedParseError::InvalidSyntax);
        }
        if frac.len() > 4 {
            return Err(FixedParseError::TooManyDecimals);
        }
        let mut mul = 1_000i128;
        for b in frac.bytes() {
            let digit = (b - b'0') as i128;
            frac_val += digit * mul;
            mul /= 10;
        }
    }

    let scale = Fixed64::SCALE as i128;
    let total_abs = int_val
        .checked_mul(scale)
        .and_then(|v| v.checked_add(frac_val))
        .ok_or(FixedParseError::Overflow)?;

    let signed = if negative { -total_abs } else { total_abs };
    if signed < i64::MIN as i128 || signed > i64::MAX as i128 {
        return Err(FixedParseError::Overflow);
    }

    Ok(Fixed64::from_raw(signed as i64))
}

/// Форматирует `Fixed64` в точную десятичную строку с точкой (гарантированный round-trip).
pub fn format_fixed64(value: Fixed64) -> String {
    let raw = value.raw() as i128;
    let negative = raw < 0;
    let abs = if negative { -raw } else { raw };
    let scale = Fixed64::SCALE as i128;
    let int_part = abs / scale;
    let frac_part = abs % scale;

    let mut frac_str = format!("{:04}", frac_part);
    while frac_str.len() > 1 && frac_str.ends_with('0') {
        frac_str.pop();
    }

    if negative {
        format!("-{}.{}", int_part, frac_str)
    } else {
        format!("{}.{}", int_part, frac_str)
    }
}

/// Значение поля в AST `.dsl`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DslValue {
    String(String),
    Bool(bool),
    Int(i64),
    Fixed(Fixed64),
    List(Vec<DslValue>),
    Block(Vec<DslField>),
    /// Именованный вложенный блок: `key "id" { ... }` (например, `option "accept" { ... }`).
    NamedBlock {
        id: String,
        fields: Vec<DslField>,
    },
}

impl DslValue {
    pub fn type_name_ru(&self) -> &'static str {
        match self {
            Self::String(_) => "строка",
            Self::Bool(_) => "bool",
            Self::Int(_) => "целое число",
            Self::Fixed(_) => "дробное Fixed64",
            Self::List(_) => "список",
            Self::Block(_) => "блок",
            Self::NamedBlock { .. } => "именованный блок",
        }
    }
}

/// Присваивание `<key> = <value>` внутри объявления или вложенного блока.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DslField {
    pub leading_comments: Vec<String>,
    pub key: String,
    pub value: DslValue,
    pub span: Span,
}

/// Верхнеуровневое объявление `<kind> "<id>" { ... }` или синглтон `<kind> { ... }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DslDecl {
    pub leading_comments: Vec<String>,
    pub kind: String,
    pub id: Option<String>,
    pub fields: Vec<DslField>,
    pub span: Span,
}

/// Полный `.dsl`-документ с сохранёнными комментариями и порядком объявлений/полей.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DslDocument {
    pub decls: Vec<DslDecl>,
    pub trailing_comments: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum TokenKind {
    Ident(String),
    StringLit(String),
    NumberLit(String),
    Comment(String),
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Equals,
    Comma,
    Semicolon,
    Eof,
}

#[derive(Clone, Debug)]
struct Token {
    kind: TokenKind,
    span: Span,
}

struct Lexer<'a> {
    chars: core::iter::Peekable<core::str::Chars<'a>>,
    line: usize,
    col: usize,
}

impl<'a> Lexer<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            chars: input.chars().peekable(),
            line: 1,
            col: 1,
        }
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.chars.next()?;
        if ch == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(ch)
    }

    fn peek(&mut self) -> Option<char> {
        self.chars.peek().copied()
    }

    fn span(&self) -> Span {
        Span {
            line: self.line,
            column: self.col,
        }
    }

    fn skip_ws(&mut self) {
        while let Some(ch) = self.peek() {
            if ch.is_whitespace() {
                let _ = self.bump();
            } else {
                break;
            }
        }
    }

    fn tokenize(mut self, path: Option<&Path>, report: &mut DiagnosticReport) -> Vec<Token> {
        let mut tokens = Vec::new();
        let path_buf = path.map(Path::to_path_buf);

        loop {
            self.skip_ws();
            let span = self.span();
            let Some(ch) = self.peek() else {
                tokens.push(Token {
                    kind: TokenKind::Eof,
                    span,
                });
                break;
            };

            match ch {
                '#' => {
                    let mut text = String::new();
                    while let Some(c) = self.bump() {
                        if c == '\n' {
                            break;
                        }
                        if c != '\r' {
                            text.push(c);
                        }
                    }
                    tokens.push(Token {
                        kind: TokenKind::Comment(text),
                        span,
                    });
                }
                '{' => {
                    let _ = self.bump();
                    tokens.push(Token {
                        kind: TokenKind::LBrace,
                        span,
                    });
                }
                '}' => {
                    let _ = self.bump();
                    tokens.push(Token {
                        kind: TokenKind::RBrace,
                        span,
                    });
                }
                '[' => {
                    let _ = self.bump();
                    tokens.push(Token {
                        kind: TokenKind::LBracket,
                        span,
                    });
                }
                ']' => {
                    let _ = self.bump();
                    tokens.push(Token {
                        kind: TokenKind::RBracket,
                        span,
                    });
                }
                '=' => {
                    let _ = self.bump();
                    tokens.push(Token {
                        kind: TokenKind::Equals,
                        span,
                    });
                }
                ',' => {
                    let _ = self.bump();
                    tokens.push(Token {
                        kind: TokenKind::Comma,
                        span,
                    });
                }
                ';' => {
                    let _ = self.bump();
                    tokens.push(Token {
                        kind: TokenKind::Semicolon,
                        span,
                    });
                }
                '"' => {
                    let _ = self.bump();
                    let mut val = String::new();
                    let mut closed = false;
                    while let Some(c) = self.bump() {
                        if c == '"' {
                            closed = true;
                            break;
                        } else if c == '\\' {
                            match self.bump() {
                                Some('n') => val.push('\n'),
                                Some('t') => val.push('\t'),
                                Some('r') => val.push('\r'),
                                Some('\\') => val.push('\\'),
                                Some('"') => val.push('"'),
                                Some(other) => {
                                    report.push_error_at(
                                        "DSL_SYNTAX_ERROR",
                                        format!(
                                            "Неизвестная escape-последовательность '\\{}'",
                                            other
                                        ),
                                        path_buf.clone(),
                                        Some(self.line),
                                        Some(self.col.saturating_sub(1)),
                                        Some("Допустимы \\\", \\\\, \\n, \\t, \\r.".to_string()),
                                    );
                                    val.push(other);
                                }
                                None => break,
                            }
                        } else {
                            val.push(c);
                        }
                    }
                    if !closed {
                        report.push_error_at(
                            "DSL_SYNTAX_ERROR",
                            "Незакрытый строковый литерал",
                            path_buf.clone(),
                            Some(span.line),
                            Some(span.column),
                            Some("Добавьте закрывающую кавычку '\"'.".to_string()),
                        );
                    }
                    tokens.push(Token {
                        kind: TokenKind::StringLit(val),
                        span,
                    });
                }
                c if c.is_ascii_digit() || c == '-' || c == '+' => {
                    let mut num = String::new();
                    if let Some(first) = self.bump() {
                        num.push(first);
                    }
                    while let Some(next) = self.peek() {
                        if next.is_ascii_alphanumeric() || next == '.' || next == '_' {
                            if let Some(consumed) = self.bump() {
                                num.push(consumed);
                            }
                        } else {
                            break;
                        }
                    }
                    tokens.push(Token {
                        kind: TokenKind::NumberLit(num),
                        span,
                    });
                }
                c if is_ident_start(c) => {
                    let mut ident = String::new();
                    while let Some(next) = self.peek() {
                        if is_ident_continue(next) {
                            if let Some(consumed) = self.bump() {
                                ident.push(consumed);
                            }
                        } else {
                            break;
                        }
                    }
                    tokens.push(Token {
                        kind: TokenKind::Ident(ident),
                        span,
                    });
                }
                other => {
                    let _ = self.bump();
                    report.push_error_at(
                        "DSL_SYNTAX_ERROR",
                        format!("Неожиданный символ '{}'", other),
                        path_buf.clone(),
                        Some(span.line),
                        Some(span.column),
                        Some("Удалите лишний символ или заключите текст в кавычки.".to_string()),
                    );
                }
            }
        }

        tokens
    }
}

fn is_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_'
}

fn is_ident_continue(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '.'
}

struct Parser<'a> {
    tokens: Vec<Token>,
    pos: usize,
    path: Option<&'a Path>,
    report: &'a mut DiagnosticReport,
}

impl<'a> Parser<'a> {
    fn new(tokens: Vec<Token>, path: Option<&'a Path>, report: &'a mut DiagnosticReport) -> Self {
        Self {
            tokens,
            pos: 0,
            path,
            report,
        }
    }

    fn peek(&self) -> &Token {
        self.tokens
            .get(self.pos)
            .or_else(|| self.tokens.last())
            .unwrap_or(&EOF_TOKEN)
    }

    fn bump(&mut self) -> Token {
        if let Some(tok) = self.tokens.get(self.pos).cloned() {
            self.pos += 1;
            tok
        } else {
            EOF_TOKEN.clone()
        }
    }

    fn is_eof(&self) -> bool {
        matches!(self.peek().kind, TokenKind::Eof)
    }

    fn path_buf(&self) -> Option<std::path::PathBuf> {
        self.path.map(Path::to_path_buf)
    }

    fn collect_comments(&mut self) -> Vec<String> {
        let mut comments = Vec::new();
        while let TokenKind::Comment(c) = &self.peek().kind {
            comments.push(c.clone());
            let _ = self.bump();
        }
        comments
    }

    fn skip_separators_and_collect(&mut self) -> Vec<String> {
        let mut comments = Vec::new();
        loop {
            match &self.peek().kind {
                TokenKind::Semicolon | TokenKind::Comma => {
                    let _ = self.bump();
                }
                TokenKind::Comment(c) => {
                    comments.push(c.clone());
                    let _ = self.bump();
                }
                _ => break,
            }
        }
        comments
    }

    fn parse_document(&mut self) -> DslDocument {
        let mut decls = Vec::new();
        let mut pending_comments = Vec::new();

        while !self.is_eof() {
            let mut extra = self.skip_separators_and_collect();
            pending_comments.append(&mut extra);
            if self.is_eof() {
                break;
            }

            let decl_comments = core::mem::take(&mut pending_comments);
            let tok = self.peek().clone();
            let TokenKind::Ident(kind) = tok.kind else {
                self.report.push_error_at(
                    "DSL_SYNTAX_ERROR",
                    "Ожидалось имя верхнеуровневого объявления (например, country, good, defines)",
                    self.path_buf(),
                    Some(tok.span.line),
                    Some(tok.span.column),
                    Some("Формат блока: kind \"id\" { ... } или defines { ... }.".to_string()),
                );
                let _ = self.bump();
                self.sync_to_top_level();
                continue;
            };
            let _ = self.bump();

            let id = match self.peek().kind.clone() {
                TokenKind::StringLit(s) => {
                    let _ = self.bump();
                    Some(s)
                }
                TokenKind::LBrace => None,
                _ => {
                    let bad = self.peek().span;
                    self.report.push_error_at(
                        "DSL_SYNTAX_ERROR",
                        format!("После '{}' ожидался строковый id или '{{'", kind),
                        self.path_buf(),
                        Some(bad.line),
                        Some(bad.column),
                        Some(
                            "Используйте kind \"id\" { ... } или синглтон defines { ... }."
                                .to_string(),
                        ),
                    );
                    self.sync_to_top_level();
                    continue;
                }
            };

            let _ = self.collect_comments();
            if !matches!(self.peek().kind, TokenKind::LBrace) {
                let bad = self.peek().span;
                self.report.push_error_at(
                    "DSL_SYNTAX_ERROR",
                    format!("Ожидалась открывающая '{{' для блока '{}'", kind),
                    self.path_buf(),
                    Some(bad.line),
                    Some(bad.column),
                    Some("Добавьте '{' перед списком полей блока.".to_string()),
                );
                self.sync_to_top_level();
                continue;
            }
            let _ = self.bump();

            let fields = self.parse_fields_until_rbrace();
            decls.push(DslDecl {
                leading_comments: decl_comments,
                kind,
                id,
                fields,
                span: tok.span,
            });
        }

        DslDocument {
            decls,
            trailing_comments: pending_comments,
        }
    }

    fn parse_fields_until_rbrace(&mut self) -> Vec<DslField> {
        let mut fields = Vec::new();

        loop {
            let leading_comments = self.skip_separators_and_collect();
            match self.peek().kind {
                TokenKind::RBrace => {
                    let _ = self.bump();
                    return fields;
                }
                TokenKind::Eof => {
                    let sp = self.peek().span;
                    self.report.push_error_at(
                        "DSL_SYNTAX_ERROR",
                        "Незакрытый блок '{': ожидалась '}'",
                        self.path_buf(),
                        Some(sp.line),
                        Some(sp.column),
                        Some("Добавьте закрывающую '}' в конце блока.".to_string()),
                    );
                    return fields;
                }
                _ => {}
            }

            let key_tok = self.bump();
            let key = match key_tok.kind {
                TokenKind::Ident(k) | TokenKind::StringLit(k) => k,
                _ => {
                    self.report.push_error_at(
                        "DSL_SYNTAX_ERROR",
                        "Ожидалось имя поля (идентификатор или строка)",
                        self.path_buf(),
                        Some(key_tok.span.line),
                        Some(key_tok.span.column),
                        Some("Поля записываются в виде key = value.".to_string()),
                    );
                    self.sync_field();
                    continue;
                }
            };

            let _ = self.collect_comments();
            if let TokenKind::StringLit(id) = self.peek().kind.clone()
                && let Some(next) = self.tokens.get(self.pos + 1)
                && matches!(next.kind, TokenKind::LBrace)
            {
                let _ = self.bump();
                let _ = self.bump();
                let nested = self.parse_fields_until_rbrace();
                fields.push(DslField {
                    leading_comments,
                    key,
                    value: DslValue::NamedBlock { id, fields: nested },
                    span: key_tok.span,
                });
                continue;
            }
            if !matches!(self.peek().kind, TokenKind::Equals) {
                let bad = self.peek().span;
                self.report.push_error_at(
                    "DSL_SYNTAX_ERROR",
                    format!("После ключа '{}' ожидался знак '='", key),
                    self.path_buf(),
                    Some(bad.line),
                    Some(bad.column),
                    Some("Поля записываются в виде key = value.".to_string()),
                );
                self.sync_field();
                continue;
            }
            let _ = self.bump();

            let _ = self.collect_comments();
            if let Some(value) = self.parse_value() {
                fields.push(DslField {
                    leading_comments,
                    key,
                    value,
                    span: key_tok.span,
                });
            } else {
                self.sync_field();
            }
        }
    }

    fn parse_value(&mut self) -> Option<DslValue> {
        let tok = self.bump();
        match tok.kind {
            TokenKind::StringLit(s) => Some(DslValue::String(s)),
            TokenKind::Ident(ident) => match ident.as_str() {
                "true" => Some(DslValue::Bool(true)),
                "false" => Some(DslValue::Bool(false)),
                _ => {
                    self.report.push_error_at(
                        "DSL_SYNTAX_ERROR",
                        format!("Неожиданный идентификатор '{}' в позиции значения", ident),
                        self.path_buf(),
                        Some(tok.span.line),
                        Some(tok.span.column),
                        Some("Строковые значения заключайте в кавычки, для bool используйте true/false.".to_string()),
                    );
                    None
                }
            },
            TokenKind::NumberLit(raw) => {
                if raw.contains('.') {
                    match parse_fixed64(&raw) {
                        Ok(val) => Some(DslValue::Fixed(val)),
                        Err(err) => {
                            let hint = match err {
                                FixedParseError::TooManyDecimals => {
                                    "Fixed64 поддерживает не более 4 знаков после точки."
                                        .to_string()
                                }
                                FixedParseError::Overflow => {
                                    "Число выходит за диапазон Fixed64 (i64 при масштабе 10_000)."
                                        .to_string()
                                }
                                _ => "Используйте формат вроде 12.5 или -0.2500.".to_string(),
                            };
                            self.report.push_error_at(
                                "DSL_INVALID_FIXED64",
                                format!("Некорректное число Fixed64 '{}': {}", raw, err),
                                self.path_buf(),
                                Some(tok.span.line),
                                Some(tok.span.column),
                                Some(hint),
                            );
                            None
                        }
                    }
                } else {
                    match raw.parse::<i64>() {
                        Ok(v) => Some(DslValue::Int(v)),
                        Err(_) => {
                            self.report.push_error_at(
                                "DSL_SYNTAX_ERROR",
                                format!("Некорректное целое число '{}'", raw),
                                self.path_buf(),
                                Some(tok.span.line),
                                Some(tok.span.column),
                                Some(
                                    "Целое число должно помещаться в знаковый 64-битный диапазон."
                                        .to_string(),
                                ),
                            );
                            None
                        }
                    }
                }
            }
            TokenKind::LBracket => {
                let mut items = Vec::new();
                loop {
                    let _ = self.skip_separators_and_collect();
                    match self.peek().kind {
                        TokenKind::RBracket => {
                            let _ = self.bump();
                            return Some(DslValue::List(items));
                        }
                        TokenKind::Eof => {
                            let sp = self.peek().span;
                            self.report.push_error_at(
                                "DSL_SYNTAX_ERROR",
                                "Незакрытый список '[': ожидалась ']'",
                                self.path_buf(),
                                Some(sp.line),
                                Some(sp.column),
                                Some("Добавьте закрывающую ']' в конце списка.".to_string()),
                            );
                            return Some(DslValue::List(items));
                        }
                        _ => {}
                    }
                    if let Some(item) = self.parse_value() {
                        items.push(item);
                    } else {
                        // Не зацикливаемся на ошибочном элементе.
                        if !matches!(
                            self.peek().kind,
                            TokenKind::Comma | TokenKind::RBracket | TokenKind::Eof
                        ) {
                            let _ = self.bump();
                        }
                    }
                }
            }
            TokenKind::LBrace => {
                let fields = self.parse_fields_until_rbrace();
                Some(DslValue::Block(fields))
            }
            _ => {
                self.report.push_error_at(
                    "DSL_SYNTAX_ERROR",
                    "Ожидалось значение (строка, число, bool, список [...] или блок {...})",
                    self.path_buf(),
                    Some(tok.span.line),
                    Some(tok.span.column),
                    Some("Проверьте синтаксис значения после '='.".to_string()),
                );
                None
            }
        }
    }

    fn sync_field(&mut self) {
        while !self.is_eof() {
            match self.peek().kind {
                TokenKind::RBrace => break,
                TokenKind::Semicolon => {
                    let _ = self.bump();
                    break;
                }
                TokenKind::Ident(_) => {
                    if let Some(next) = self.tokens.get(self.pos + 1)
                        && matches!(next.kind, TokenKind::Equals)
                    {
                        break;
                    }
                    let _ = self.bump();
                }
                _ => {
                    let _ = self.bump();
                }
            }
        }
    }

    fn sync_to_top_level(&mut self) {
        let mut depth: usize = 0;
        while !self.is_eof() {
            match self.peek().kind {
                TokenKind::LBrace => {
                    depth = depth.saturating_add(1);
                    let _ = self.bump();
                }
                TokenKind::RBrace => {
                    let _ = self.bump();
                    if depth == 0 {
                        break;
                    }
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        break;
                    }
                }
                _ => {
                    let _ = self.bump();
                }
            }
        }
    }
}

const EOF_TOKEN: Token = Token {
    kind: TokenKind::Eof,
    span: Span { line: 1, column: 1 },
};

/// Парсит текст `.dsl` в AST без паник, собирая все ошибки в `DiagnosticReport`.
pub fn parse_dsl_document(
    source: &str,
    path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> DslDocument {
    let tokens = Lexer::new(source).tokenize(path, report);
    Parser::new(tokens, path, report).parse_document()
}

/// Детерминированно форматирует `DslDocument` с отступом 4 пробела, сохраняя комментарии и порядок.
pub fn format_dsl_document(doc: &DslDocument) -> String {
    let mut out = String::new();

    for (idx, decl) in doc.decls.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        for c in &decl.leading_comments {
            out.push_str(c);
            out.push('\n');
        }
        out.push_str(&decl.kind);
        if let Some(id) = &decl.id {
            out.push(' ');
            push_escaped_string(&mut out, id);
        }
        out.push_str(" {\n");
        for field in &decl.fields {
            format_field(&mut out, field, 1);
        }
        out.push_str("}\n");
    }

    if !doc.trailing_comments.is_empty() && !doc.decls.is_empty() {
        out.push('\n');
    }
    for c in &doc.trailing_comments {
        out.push_str(c);
        out.push('\n');
    }

    out
}

fn format_field(out: &mut String, field: &DslField, indent: usize) {
    for c in &field.leading_comments {
        push_indent(out, indent);
        out.push_str(c);
        out.push('\n');
    }
    push_indent(out, indent);
    if is_bare_key(&field.key) {
        out.push_str(&field.key);
    } else {
        push_escaped_string(out, &field.key);
    }
    if let DslValue::NamedBlock { id, fields } = &field.value {
        out.push(' ');
        push_escaped_string(out, id);
        if fields.is_empty() {
            out.push_str(" {}");
        } else {
            out.push_str(" {\n");
            for nested in fields {
                format_field(out, nested, indent + 1);
            }
            push_indent(out, indent);
            out.push('}');
        }
    } else {
        out.push_str(" = ");
        format_value(out, &field.value, indent);
    }
    out.push('\n');
}

fn format_value(out: &mut String, val: &DslValue, indent: usize) {
    match val {
        DslValue::String(s) => push_escaped_string(out, s),
        DslValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        DslValue::Int(i) => out.push_str(&i.to_string()),
        DslValue::Fixed(f) => out.push_str(&format_fixed64(*f)),
        DslValue::List(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            let has_nested = items.iter().any(|item| {
                matches!(
                    item,
                    DslValue::Block(_) | DslValue::List(_) | DslValue::NamedBlock { .. }
                )
            });
            if has_nested {
                out.push_str("[\n");
                for item in items {
                    push_indent(out, indent + 1);
                    format_value(out, item, indent + 1);
                    out.push_str(",\n");
                }
                push_indent(out, indent);
                out.push(']');
            } else {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    format_value(out, item, indent);
                }
                out.push(']');
            }
        }
        DslValue::Block(fields) => {
            if fields.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            for f in fields {
                format_field(out, f, indent + 1);
            }
            push_indent(out, indent);
            out.push('}');
        }
        DslValue::NamedBlock { id, fields } => {
            push_escaped_string(out, id);
            if fields.is_empty() {
                out.push_str(" {}");
                return;
            }
            out.push_str(" {\n");
            for f in fields {
                format_field(out, f, indent + 1);
            }
            push_indent(out, indent);
            out.push('}');
        }
    }
}

fn push_indent(out: &mut String, level: usize) {
    for _ in 0..level {
        out.push_str("    ");
    }
}

fn push_escaped_string(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
}

fn is_bare_key(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    is_ident_start(first) && chars.all(is_ident_continue)
}
