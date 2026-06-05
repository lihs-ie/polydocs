use serde::{Deserialize, Serialize};

use super::ValidationError;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BaseUrl(String);

impl BaseUrl {
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        if value.contains('\x00') {
            return Err(ValidationError::InvalidFormat {
                field: "BaseUrl".into(),
                reason: "URL must not contain null bytes".into(),
            });
        }
        if !value.starts_with("https://") {
            return Err(ValidationError::InvalidFormat {
                field: "BaseUrl".into(),
                reason: "must start with https://".into(),
            });
        }
        validate_url("BaseUrl", &value)?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct Url(String);

impl Url {
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        validate_url("Url", &value)?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn validate_url(field: &'static str, value: &str) -> Result<(), ValidationError> {
    if value.is_empty() {
        return Err(ValidationError::EmptyValue {
            field: field.into(),
        });
    }

    let parsed = url::Url::parse(value).map_err(|_| invalid_url(field, "not a valid URL"))?;
    if parsed.host_str().is_none() {
        return Err(invalid_url(field, "URL host is required"));
    }
    Ok(())
}

fn invalid_url(field: &'static str, reason: &'static str) -> ValidationError {
    ValidationError::InvalidFormat {
        field: field.into(),
        reason: reason.into(),
    }
}
