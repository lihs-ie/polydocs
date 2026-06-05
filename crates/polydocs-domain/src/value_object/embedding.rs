use super::ValidationError;

#[derive(Debug, Clone, PartialEq)]
pub struct Embedding(Vec<f32>);

impl Embedding {
    pub const DIM: usize = 384;

    pub fn new(values: Vec<f32>) -> Result<Self, ValidationError> {
        if values.len() != Self::DIM {
            return Err(ValidationError::OutOfRange {
                field: "Embedding.dim".into(),
            });
        }
        Ok(Self(values))
    }

    pub fn as_slice(&self) -> &[f32] {
        &self.0
    }
}
