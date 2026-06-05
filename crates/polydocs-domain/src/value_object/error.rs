use std::borrow::Cow;

use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ValidationError {
    #[error("invalid format: {field} - {reason}")]
    InvalidFormat {
        field: Cow<'static, str>,
        reason: String,
    },
    #[error("value out of range: {field}")]
    OutOfRange { field: Cow<'static, str> },
    #[error("empty value not allowed: {field}")]
    EmptyValue { field: Cow<'static, str> },
}
