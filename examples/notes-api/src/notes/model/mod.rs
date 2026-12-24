use serde::Serialize;
use utoipa::ToSchema;

#[derive(Clone, Serialize, ToSchema)]
pub(crate) struct Note {
    /// Server-assigned number identifying this note until the server restarts.
    pub id: u64,
    /// Original note text, including any surrounding whitespace.
    pub text: String,
}

pub(crate) struct EmptyText;
