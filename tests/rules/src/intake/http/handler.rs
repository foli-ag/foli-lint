use axum::{extract::Query, http::StatusCode, response::Redirect};
use foli_axum_rate_limit::extractor::Policy;
use sebs_utoipa_axum::response::{Json, NoContent};
use serde::Deserialize;
use serde_json::Value;
use utoipa::ToSchema;

use super::{
    extractor::Caller,
    model::{Account, Filter, Open, Outcome, SignIn},
    response::{Gone, Queued, Tracked},
};

/// Create an item
///
/// Accepts misspelled fields.
#[utoipa::path(post, path = "/open")]
pub(crate) async fn open(Json(_input): Json<Open>) -> NoContent {
    let _ = Redirect::to("/"); //~ response_location
    NoContent
}

/// Sign in
///
/// Returns the account.
#[utoipa::path(post, path = "/sign-in")]
pub(crate) async fn sign_in(Json(_input): Json<SignIn>) -> Json<Account> {
    Json(Account { code: None })
}

/// Resume a sign-in
///
/// Returns the next step.
#[utoipa::path(post, path = "/resume")]
pub(crate) async fn resume() -> Json<Outcome> {
    Json(Outcome::Done { id: 1 })
}

/// Post anything
///
/// Accepts and returns untyped JSON.
#[utoipa::path(post, path = "/untyped")]
pub(crate) async fn untyped(Json(input): Json<Value>, //~ http_typed_input
) -> Json<Value> {
    //~^ http_typed_output
    Json(input)
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Stray {
    //~^ http_model_location
    /// Text to save.
    text: String,
}

/// Save a stray
///
/// Uses Axum's own wrapper.
#[utoipa::path(post, path = "/stray")]
pub(crate) async fn stray(axum::Json(_input): axum::Json<Stray>, //~ handler_json
) -> NoContent {
    NoContent
}

/// Report a status
///
/// Pairs a raw status with its body.
#[utoipa::path(get, path = "/status", responses((status = 200)))] //~ openapi_inferred_contract
pub(crate) async fn status() -> (StatusCode, &'static str) {
    //~^ handler_result
    (StatusCode::OK, "up")
}

/// Search
///
/// Hides its query parameters.
#[utoipa::path(get, path = "/search")] //~ openapi_parameter_source
pub(crate) async fn search(Query(_filter): Query<Filter>) -> NoContent {
    NoContent
}

#[utoipa::path(get, path = "/undocumented")]
pub(crate) async fn undocumented() -> NoContent {
    //~^ openapi_operation_docs
    NoContent
}

/// Forgotten
///
/// No router mounts this.
#[utoipa::path(get, path = "/forgotten")]
pub(crate) async fn forgotten() -> NoContent {
    //~^ router_coverage
    NoContent
}

/// Show the caller
///
/// Its extractor has no description.
#[utoipa::path(get, path = "/caller")]
pub(crate) async fn caller(_caller: Caller, //~ extractor_contract
) -> NoContent {
    NoContent
}

pub(crate) struct Limit;

impl Policy for Limit {
    //~^ extractor_location
    fn admit(&self) -> bool {
        true
    }
}

/// Limit by hand
///
/// Calls the policy itself.
#[utoipa::path(post, path = "/limited")]
pub(crate) async fn limited() -> NoContent {
    Limit.admit(); //~ manual_admission
    NoContent
}

/// Queue
///
/// Returns 202 but documents 204.
#[utoipa::path(post, path = "/queued")]
pub(crate) async fn queued() -> Queued {
    Queued
}

/// Delete
///
/// Rebuilds a standard response.
#[utoipa::path(delete, path = "/gone")]
pub(crate) async fn gone() -> Gone {
    Gone
}

/// Track
///
/// Its success type has no OpenAPI description.
#[utoipa::path(get, path = "/tracked")]
#[allow(unused_parens)] // utoipa only infers, and so requires, a contract for a bare path
pub(crate) async fn tracked() -> (Tracked) {
    Tracked
}

#[cfg(test)]
mod tests {
    // Test builds are not linted, so this must stay silent.
    fn seed(_db: &mut sqlx::PgConnection) {}
}
