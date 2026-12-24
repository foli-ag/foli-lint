use axum::extract::State;
use sebs_problem::Problem;
use sebs_utoipa_axum::response::{Created, Json};

use super::{error::CreateNoteError, model::CreateNote};
use crate::notes::{NotesWorkflow, model::Note};

/// Create a note
///
/// The server assigns an ID and keeps the note in memory until it restarts.
#[utoipa::path(post, path = "/notes")]
pub(crate) async fn create_note(
    State(notes): State<NotesWorkflow>,
    Json(input): Json<CreateNote>,
) -> Result<Created<Json<Note>>, Problem<CreateNoteError>> {
    let note = notes
        .create(input.text)
        .await
        .map_err(|_| CreateNoteError::EmptyText)?;
    Ok(Created(Json(note)))
}

/// List notes
///
/// Returns all notes in creation order, or an empty array if none have been created.
#[utoipa::path(get, path = "/notes")]
pub(crate) async fn list_notes(State(notes): State<NotesWorkflow>) -> Json<Vec<Note>> {
    Json(notes.list().await)
}
