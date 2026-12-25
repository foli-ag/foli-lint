use axum::extract::FromRef;

use crate::notes::Notes;

#[derive(Clone, Default)]
pub struct AppState {
    notes: Notes,
}

impl FromRef<AppState> for Notes {
    fn from_ref(state: &AppState) -> Self {
        state.notes.clone()
    }
}
