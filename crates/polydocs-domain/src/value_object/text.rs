use serde::{Deserialize, Serialize};

use super::ValidationError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryName(String);

impl LibraryName {
    pub const MAX_CHARS: usize = 100;

    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let trimmed = value.into().trim().to_string();
        if trimmed.is_empty() {
            return Err(empty("LibraryName"));
        }
        if trimmed.chars().count() > Self::MAX_CHARS {
            return Err(out_of_range("LibraryName"));
        }
        Ok(Self(trimmed))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DocsPath(String);

impl DocsPath {
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        use std::path::Component;
        let value = value.into();
        if value.is_empty() {
            return Err(empty("DocsPath"));
        }
        if value.contains('\x00') {
            return Err(ValidationError::InvalidFormat {
                field: "DocsPath".into(),
                reason: "path must not contain null bytes".into(),
            });
        }
        if std::path::Path::new(&value)
            .components()
            .any(|component| component == Component::ParentDir)
        {
            return Err(ValidationError::InvalidFormat {
                field: "DocsPath".into(),
                reason: "path traversal is not allowed".into(),
            });
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkContent(String);

impl ChunkContent {
    pub const MAX_BYTES: usize = 65_536;

    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        if value.trim().is_empty() {
            return Err(empty("ChunkContent"));
        }
        if value.len() > Self::MAX_BYTES {
            return Err(out_of_range("ChunkContent"));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Title(String);

impl Title {
    pub const MAX_CHARS: usize = 512;

    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        if value.chars().count() > Self::MAX_CHARS {
            return Err(out_of_range("Title"));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionSignature(String);

impl FunctionSignature {
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        if value.trim().is_empty() {
            return Err(empty("FunctionSignature"));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn empty(field: &'static str) -> ValidationError {
    ValidationError::EmptyValue {
        field: field.into(),
    }
}

fn out_of_range(field: &'static str) -> ValidationError {
    ValidationError::OutOfRange {
        field: field.into(),
    }
}
