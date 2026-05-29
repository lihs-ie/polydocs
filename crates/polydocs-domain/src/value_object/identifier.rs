use serde::{Deserialize, Serialize};

use super::ValidationError;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LibraryIdentifier(String);

impl LibraryIdentifier {
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        validate_kebab_case("LibraryIdentifier", &value)?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PresetIdentifier(String);

impl PresetIdentifier {
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        validate_kebab_case("PresetIdentifier", &value)?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DocumentIdentifier(i64);

impl DocumentIdentifier {
    pub fn new(value: i64) -> Result<Self, ValidationError> {
        if value <= 0 {
            return Err(ValidationError::OutOfRange {
                field: "DocumentIdentifier".into(),
            });
        }
        Ok(Self(value))
    }

    pub fn as_i64(&self) -> i64 {
        self.0
    }
}

impl From<i64> for DocumentIdentifier {
    fn from(value: i64) -> Self {
        Self(value)
    }
}

fn validate_kebab_case(field: &'static str, value: &str) -> Result<(), ValidationError> {
    if value.is_empty() {
        return Err(ValidationError::EmptyValue {
            field: field.into(),
        });
    }

    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return Err(ValidationError::EmptyValue {
            field: field.into(),
        });
    };
    if !first.is_ascii_lowercase() {
        return Err(invalid_kebab_case(field));
    }

    if !chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-') {
        return Err(invalid_kebab_case(field));
    }

    Ok(())
}

fn invalid_kebab_case(field: &'static str) -> ValidationError {
    ValidationError::InvalidFormat {
        field: field.into(),
        reason: "must match ^[a-z][a-z0-9-]*$".into(),
    }
}
