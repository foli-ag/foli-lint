use serde::Deserialize;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateNote {
    /// Text to save. Include at least one non-whitespace character.
    pub(super) text: String,
}
