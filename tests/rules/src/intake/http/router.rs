use sebs_utoipa_axum::response::NoContent;
use utoipa_axum::{router::OpenApiRouter, routes};

use super::handler;
use crate::{open_api::route, state::AppState};

pub(crate) fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .merge(route!(handler::open))
        .merge(route!(handler::sign_in))
        .merge(route!(handler::resume))
        .merge(route!(handler::untyped))
        .merge(route!(handler::stray))
        .merge(route!(handler::status))
        .merge(route!(handler::search))
        .merge(route!(handler::undocumented))
        .merge(route!(handler::caller))
        .merge(route!(handler::limited))
        .merge(route!(handler::queued))
        .merge(route!(handler::gone))
        .merge(route!(handler::tracked))
}

pub(crate) fn unshared() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(handler::open)) //~ router_registration
}

/// Wrong module
///
/// Handlers belong in handler.rs.
#[utoipa::path(get, path = "/wrong")]
pub(crate) async fn wrong() -> NoContent {
    //~^ handler_location
    NoContent
}
