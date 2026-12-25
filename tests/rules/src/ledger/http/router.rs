use axum::extract::FromRef;
use utoipa_axum::router::OpenApiRouter;

use super::handler;
use crate::{ledger::LedgerWorkflow, open_api::route, state::AppState};

pub(crate) fn routes<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    AppState: FromRef<S>,
    LedgerWorkflow: FromRef<S>,
{
    route!(handler::entries)
        .merge(route!(handler::tally))
        .merge(route!(handler::close))
}

pub(crate) fn bound() -> OpenApiRouter {
    routes().with_state(AppState::default()) //~ router_state_binding
}

pub(crate) fn split() -> axum::Router<AppState> {
    routes().split_for_parts().0 //~ router_composition
}
