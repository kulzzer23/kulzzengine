use core::fmt;
use serde::Serialize;
use std::path::PathBuf;

/// Severity level of a diagnostic message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Info => write!(f, "INFO"),
            Self::Warning => write!(f, "WARN"),
            Self::Error => write!(f, "ERROR"),
        }
    }
}

/// Structured diagnostic entry for VFS, manifest, and DSL validation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    pub user_hint: Option<String>,
    pub path: Option<PathBuf>,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}][{}] {}", self.severity, self.code, self.message)?;
        if let Some(path) = &self.path {
            write!(f, " ({}", path.display())?;
            if let Some(line) = self.line {
                write!(f, ":{}", line)?;
                if let Some(col) = self.column {
                    write!(f, ":{}", col)?;
                }
            }
            write!(f, ")")?;
        }
        if let Some(hint) = &self.user_hint {
            write!(f, " — hint: {}", hint)?;
        }
        Ok(())
    }
}

/// Collection of diagnostics gathered without panicking on invalid external data.
#[derive(Clone, Debug, Default, Serialize)]
pub struct DiagnosticReport {
    pub items: Vec<Diagnostic>,
}

impl DiagnosticReport {
    pub fn new() -> Self {
        Self { items: Vec::new() }
    }

    pub fn push_error(
        &mut self,
        code: &'static str,
        message: impl Into<String>,
        path: Option<PathBuf>,
    ) {
        self.items.push(Diagnostic {
            severity: Severity::Error,
            code,
            message: message.into(),
            user_hint: None,
            path,
            line: None,
            column: None,
        });
    }

    pub fn push_error_at(
        &mut self,
        code: &'static str,
        message: impl Into<String>,
        path: Option<PathBuf>,
        line: Option<usize>,
        column: Option<usize>,
        user_hint: Option<String>,
    ) {
        self.items.push(Diagnostic {
            severity: Severity::Error,
            code,
            message: message.into(),
            user_hint,
            path,
            line,
            column,
        });
    }

    pub fn push_warning(
        &mut self,
        code: &'static str,
        message: impl Into<String>,
        path: Option<PathBuf>,
    ) {
        self.items.push(Diagnostic {
            severity: Severity::Warning,
            code,
            message: message.into(),
            user_hint: None,
            path,
            line: None,
            column: None,
        });
    }

    pub fn push_warning_at(
        &mut self,
        code: &'static str,
        message: impl Into<String>,
        path: Option<PathBuf>,
        line: Option<usize>,
        column: Option<usize>,
        user_hint: Option<String>,
    ) {
        self.items.push(Diagnostic {
            severity: Severity::Warning,
            code,
            message: message.into(),
            user_hint,
            path,
            line,
            column,
        });
    }

    pub fn push_info(
        &mut self,
        code: &'static str,
        message: impl Into<String>,
        path: Option<PathBuf>,
    ) {
        self.items.push(Diagnostic {
            severity: Severity::Info,
            code,
            message: message.into(),
            user_hint: None,
            path,
            line: None,
            column: None,
        });
    }

    pub fn push_info_at(
        &mut self,
        code: &'static str,
        message: impl Into<String>,
        path: Option<PathBuf>,
        line: Option<usize>,
        column: Option<usize>,
        user_hint: Option<String>,
    ) {
        self.items.push(Diagnostic {
            severity: Severity::Info,
            code,
            message: message.into(),
            user_hint,
            path,
            line,
            column,
        });
    }

    pub fn has_errors(&self) -> bool {
        self.items.iter().any(|d| d.severity == Severity::Error)
    }

    pub fn has_warnings(&self) -> bool {
        self.items.iter().any(|d| d.severity == Severity::Warning)
    }

    pub fn is_ok_strict(&self) -> bool {
        !self.has_errors() && !self.has_warnings()
    }

    pub fn merge(&mut self, other: Self) {
        self.items.extend(other.items);
    }
}
