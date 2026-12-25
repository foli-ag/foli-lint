//! Check both rejected and justified exceptions in isolation.
#![cfg_attr(
    foli_lint,
    allow(
        foli::handler_location,
        foli::http_model_location,
        reason = "This fixture keeps the requests and their handlers in one module"
    )
)]
use sebs_utoipa_axum::response::{Json, NoContent};
use serde::Deserialize;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
#[cfg_attr(foli_lint, allow(foli::correctness, reason = "partner adds fields"))]
pub(crate) struct Grouped {
    //~^ exception
    /// Text to save.
    pub text: String,
}

#[derive(Deserialize, ToSchema)]
#[cfg_attr(foli_lint, allow(foli::http_unknown_fields, reason = " "))] //~ exception
pub(crate) struct Blank {
    /// Text to save.
    pub text: String,
}

#[derive(Deserialize, ToSchema)]
#[cfg_attr(
    foli_lint,
    allow(foli::http_unknown_fields, reason = "partner adds fields")
)]
pub(crate) struct Explained {
    /// Text to save.
    pub text: String,
}

#[utoipa::path(post, path = "/grouped")]
pub(crate) async fn grouped(Json(_input): Json<Grouped>) -> NoContent {
    NoContent
}

#[utoipa::path(post, path = "/blank")]
pub(crate) async fn blank(Json(_input): Json<Blank>) -> NoContent {
    NoContent
}

#[utoipa::path(post, path = "/explained")]
pub(crate) async fn explained(Json(_input): Json<Explained>) -> NoContent {
    NoContent
}
