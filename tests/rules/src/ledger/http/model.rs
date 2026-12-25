use serde::Serialize;
use utoipa::ToSchema;

#[derive(Serialize, ToSchema)]
pub(crate) struct TallyView {
    /// Tally number.
    pub id: i64,
    /// Sum of the entries.
    pub total: i64,
}
