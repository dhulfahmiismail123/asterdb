use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("row not found")]
    RowNotFound,
    #[error("unique constraint violation: {0}")]
    UniqueViolation(String),
    #[error("foreign key constraint violation: {0}")]
    ForeignKeyViolation(String),
    #[error("check constraint violation: {0}")]
    CheckViolation(String),
    #[error("migration checksum mismatch for tag: {tag}")]
    MigrationChecksumMismatch { tag: String },
    #[error("invalid parameter: {0}")]
    InvalidParameter(String),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("database error: {0}")]
    Database(String),
}

impl Error {
    pub fn from_sqlite_code(code: Option<&str>, message: &str) -> Self {
        let detail = extract_constraint_detail(message);
        match code {
            Some("2067") => Self::UniqueViolation(detail),
            Some("787") => Self::ForeignKeyViolation(detail),
            Some("275") => Self::CheckViolation(detail),
            _ => Self::Database(message.to_string()),
        }
    }

    pub fn from_postgres_code(code: Option<&str>, constraint: Option<&str>, message: &str) -> Self {
        let detail = constraint
            .map(ToString::to_string)
            .unwrap_or_else(|| extract_constraint_detail(message));
        match code {
            Some("23505") => Self::UniqueViolation(detail),
            Some("23503") => Self::ForeignKeyViolation(detail),
            Some("23514") => Self::CheckViolation(detail),
            _ => Self::Database(message.to_string()),
        }
    }
}

fn extract_constraint_detail(message: &str) -> String {
    if let Some((_, rhs)) = message.rsplit_once(':') {
        let trimmed = rhs.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    message.to_string()
}
