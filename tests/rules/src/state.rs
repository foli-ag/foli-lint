use axum::extract::FromRef;

use crate::ledger::LedgerWorkflow;

#[derive(Clone, Default)]
pub(crate) struct AppState {
    ledger: LedgerWorkflow,
}

impl FromRef<AppState> for LedgerWorkflow {
    fn from_ref(state: &AppState) -> Self {
        state.ledger.clone()
    }
}
