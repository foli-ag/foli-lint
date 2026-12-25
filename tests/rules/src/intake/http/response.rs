use std::collections::BTreeMap;

use axum::{
    http::{HeaderValue, StatusCode, header::SET_COOKIE},
    response::{IntoResponse, Response},
};
use sebs_utoipa_axum::response::{Accepted, NoContent};
use utoipa::{
    IntoResponses,
    openapi::{RefOr, Response as ApiResponse},
};

pub(crate) struct Queued;

impl IntoResponse for Queued {
    fn into_response(self) -> Response {
        Accepted(()).into_response() //~ response_status_mismatch
    }
}

impl IntoResponses for Queued {
    fn responses() -> BTreeMap<String, RefOr<ApiResponse>> {
        NoContent::responses()
    }
}

pub(crate) struct Gone;

impl IntoResponse for Gone {
    fn into_response(self) -> Response {
        StatusCode::NO_CONTENT.into_response() //~ response_typed_status
    }
}

impl IntoResponses for Gone {
    fn responses() -> BTreeMap<String, RefOr<ApiResponse>> {
        //~^ response_redeclared_contract
        BTreeMap::from([("204".into(), ApiResponse::new("No Content").into())])
    }
}

pub(crate) struct Tracked; //~ response_contract

impl IntoResponse for Tracked {
    fn into_response(self) -> Response {
        let mut response = NoContent.into_response();
        response
            .headers_mut()
            .insert(SET_COOKIE, HeaderValue::from_static("a=b")); //~^^ response_typed_cookie
        response
    }
}
