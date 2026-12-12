use std::path::PathBuf;

/// A failure the CLI prints as `prefixvault: {message}`.
///
/// `matches` is set for an ambiguous query. Those paths are printed after the
/// message, without the `prefixvault:` prefix.
#[derive(Debug, Clone)]
pub struct Error {
    pub message: String,
    pub matches: Vec<Located>,
}

/// One prefix that matched a query.
#[derive(Debug, Clone)]
pub struct Located {
    pub library: PathBuf,
    pub id: String,
    pub name: String,
}

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            matches: Vec::new(),
        }
    }

    pub(crate) fn ambiguous(query: &str, matches: Vec<Located>) -> Self {
        Self {
            message: format!("ambiguous query: {query}"),
            matches,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}
