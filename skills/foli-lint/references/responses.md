# Typed responses
- Return concrete successes or `Result<Success, Problem<E>>`, never status tuples.
- Use `sebs_utoipa_axum::response`: `Json<Vec<Note>>` for 200, `Created<Json<Note>>` for 201.
- Return `Accepted(())` for queued work (202), `NoContent` for empty 204.
- Wrap headers, redirects and cookies in `http/response.rs`, not handlers.
- Implement `IntoResponse` and `IntoResponses` on `NoteCreated`.
- Clear draft cookies via `(Cookie::<Draft>::clear(), Created(Json(self.0)))`, not raw headers.
- Delegate to `Created::<Json<Note>>::responses()`; extend for additional statuses or headers.
- Test each branch's status, media type, body and all `Set-Cookie` values.
