# Handlers

Start with the handler’s signature. What does the caller send? Which workflow does the handler need? What can the caller get back?

Here’s `POST /notes` from the [notes API](../anatomy.md):

```rust
// src/notes/http/handler.rs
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
```

The caller sends `CreateNote`. The workflow returns either the saved `Note` or its only failure, `EmptyText`. The handler translates that result into a 201 response or a typed problem.

Define the operation in the feature’s `http/handler.rs` and [register it](router.md) in `http/router.rs`. Private helpers don’t need route annotations.

## Extract the workflow

If a handler takes `State<AppState>` just to call `state.notes.create(...)`, ask for `State<NotesWorkflow>` instead. Tell Axum how to get it in `src/state.rs`:

```rust
impl FromRef<AppState> for NotesWorkflow {
    fn from_ref(state: &AppState) -> Self {
        state.notes.clone()
    }
}
```

Build the workflow when you create the application state. In the notes example, cloning the workflow shares the same list across requests. Calling `NotesWorkflow::default()` inside the handler would start each request with an empty list.

You can extract several dependencies, pass one to a helper, or request an optional provider like `State<Option<Federation>>`. The [aggregate state check](../architecture.md#application-state) uses the types in `foli-lint.toml`, not the spelling of `AppState`.

## Read the body last

Use `sebs_utoipa_axum::response::Json` for both requests and responses. Keep the name `Json` visible in the signature so Utoipa can recognize it. A qualified path ending in `Json` works; a renamed import or Axum’s own `Json` doesn’t meet this convention.

Put any [extractor](extractor.md) that consumes the body last. That includes wrappers such as `RateLimited<Json<CreateNote>, CreateLimit>`. A returned `Json<Note>` doesn’t consume the request body.

## Keep database work out of HTTP

A handler can check a confirmation field or parse a parameter. Let the [workflow](../workflow.md) decide whether the caller can perform the operation, acquire a connection, and call the stores.

Moving a database call into a private HTTP helper or an extractor doesn’t fix `foli::http_persistence`. Move the operation into the workflow and give it the values it needs.

There’s no required number of workflow calls. An endpoint that returns an already verified identity may need none.

## Name the response

Return a [concrete success type](response.md) such as `Json<Vec<Note>>` or `NoContent`. For a fallible handler, use `Result<Success, Problem<E>>`. Raw `Response`, `impl IntoResponse`, status tuples, and `anyhow::Result` hide information the [OpenAPI description](../open-api.md) needs.

When a workflow has several failure modes, put the [conversion](../error.md#choose-a-public-response-for-each-failure) in `http/error.rs` and use `?`. You can still match a successful outcome to choose between responses, such as a completed sign-in and a request for a second factor.
