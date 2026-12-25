use axum::{
    extract::FromRequestParts,
    http::{StatusCode, request::Parts},
};

use crate::state::AppState;

pub(crate) struct Caller;

impl FromRequestParts<AppState> for Caller {
    //~^ extractor_state
    type Rejection = StatusCode; //~ extractor_rejection

    async fn from_request_parts(_: &mut Parts, _: &AppState) -> Result<Self, Self::Rejection> {
        Ok(Self)
    }
}
