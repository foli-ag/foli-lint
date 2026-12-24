use axum::{Json, Router, routing::get};
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;

use crate::{notes, state::AppState};

#[derive(OpenApi)]
struct ApiDoc;

pub fn app() -> Router {
    let (router, spec) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .merge(notes::routes())
        .split_for_parts();

    router
        .route("/openapi.json", get(Json(spec)))
        .with_state(AppState::default())
}
