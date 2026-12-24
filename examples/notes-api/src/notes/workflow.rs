use std::sync::Arc;

use tokio::sync::RwLock;

use super::model::{EmptyText, Note};

#[derive(Clone, Default)]
pub(crate) struct NotesWorkflow {
    notes: Arc<RwLock<Vec<Note>>>,
}

impl NotesWorkflow {
    pub async fn create(&self, text: String) -> Result<Note, EmptyText> {
        if text.trim().is_empty() {
            return Err(EmptyText);
        }

        let mut notes = self.notes.write().await;
        let note = Note {
            id: notes.len() as u64 + 1,
            text,
        };
        notes.push(note.clone());
        Ok(note)
    }

    pub async fn list(&self) -> Vec<Note> {
        self.notes.read().await.clone()
    }
}
