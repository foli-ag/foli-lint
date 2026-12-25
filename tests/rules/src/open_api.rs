use axum::extract::{Query, State};
use utoipa::openapi::path::Operation;

macro_rules! route {
    ($handler:path) => {{ utoipa_axum::router::OpenApiRouter::new().routes(utoipa_axum::routes!($handler)) }};
}
pub(crate) use route;

pub(crate) trait Extractor {}

impl<T> Extractor for State<T> {}
impl<T> Extractor for Query<T> {}
impl<T> Extractor for axum::Json<T> {}
impl<T> Extractor for sebs_utoipa_axum::response::Json<T> {}

pub(crate) fn patch(operation: &mut Operation) {
    if operation.operation_id.as_deref() == Some("entries") {
        operation.summary = None; //~ openapi_operation_patch
    }
}
