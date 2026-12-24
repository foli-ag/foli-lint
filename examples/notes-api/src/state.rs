use axum::extract::FromRef;

use crate::notes::NotesWorkflow;

#[derive(Clone, Default)]
pub struct AppState {
    notes: NotesWorkflow,
}

impl FromRef<AppState> for NotesWorkflow {
    fn from_ref(state: &AppState) -> Self {
        state.notes.clone()
    }
}
