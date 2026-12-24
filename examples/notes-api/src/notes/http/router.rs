use axum::extract::FromRef;
use utoipa_axum::router::OpenApiRouter;

use super::handler;
use crate::{notes::NotesWorkflow, open_api::route};

pub fn routes<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    NotesWorkflow: FromRef<S>,
{
    route!(Notes, handler::create_note).merge(route!(Notes, handler::list_notes))
}
