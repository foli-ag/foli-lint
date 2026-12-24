# Follow a request

When you [start the notes API](#try-it-yourself), the list of notes is empty. Send this JSON body to `POST /notes`:

```json
{"text":"buy milk"}
```

The server replies with `201 Created` and a note:

```json
{"id":1,"text":"buy milk"}
```

Where did the `id` come from? Why can’t you supply your own? Those questions take you to two different files.

## What can the client send?

Open `src/notes/http/model.rs`. The [request body](http/model.md) has one field:

```rust
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateNote {
    /// Text to save. Include at least one non-whitespace character.
    pub(super) text: String,
}
```

Axum runs the `Json<CreateNote>` extractor before it calls the handler. With `deny_unknown_fields`, a client that sends an `id` gets a 422 response. The handler never runs.

But `{"text":"  "}` gets through. Two spaces make a valid string. Who decides whether they make a valid note?

## What does the handler do?

In `src/notes/http/handler.rs`, `create_note` receives the parsed body and a workflow:

```rust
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

`State(notes)` gives the [handler](http/handler.md) a handle to the same notes that `GET /notes` reads. In `src/state.rs`, `FromRef<AppState>` tells Axum how to get that handle. If the handler built a fresh workflow for every request, your new note would disappear as soon as the request ended.

## Who assigns the ID?

The [workflow](workflow.md) in `src/notes/workflow.rs` decides what counts as a note and saves it:

```rust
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
```

Blank text fails before the workflow takes the lock. Otherwise, the workflow assigns the next ID and appends the note while it holds the same write lock. Two concurrent requests can’t pick the same ID.

That shortcut works because this list only grows. If you add deletion, you’ll need a different way to allocate IDs. If you switch to PostgreSQL, the workflow can open a transaction and ask a [store](store.md) to insert the note.

## What comes back?

The [domain model](model.md) in `src/notes/model/mod.rs` now has both fields:

```rust
#[derive(Clone, Serialize, ToSchema)]
pub(crate) struct Note {
    /// Server-assigned number identifying this note until the server restarts.
    pub id: u64,
    /// Original note text, including any surrounding whitespace.
    pub text: String,
}
```

On success, `Created(Json(note))` sends that value with status 201. The list handler uses `Json<Vec<Note>>`, so the items you read back have the same shape.

If the workflow returned `EmptyText`, the handler turns it into the [HTTP problem](error.md) defined in `src/notes/http/error.rs`. The client gets a 422 with the title “Note text must not be blank”. That’s the same status as the extra `id` case, but a different reason. Neither request adds a note.

## Where does the route appear?

In `src/notes/http/router.rs`, the feature [registers both handlers](http/router.md):

```rust
route!(Notes, handler::create_note).merge(route!(Notes, handler::list_notes))
```

`src/router.rs` merges those routes into the app and serves their [OpenAPI description](open-api.md) at `/openapi.json`. The [HTTP tests](https://github.com/foli-ag/foli-lint/blob/main/examples/notes-api/tests/http.rs) check both sides: what clients actually receive and what the document says they’ll receive.

## Try it yourself

From the [example project](index.md#try-the-notes-api) in `examples/notes-api`, start the server:

```nu
cargo run --locked
```

If you started the server with [Nix](architecture.md#using-nix), you can skip that step.

In a second Nushell session, create a note, list the notes, and inspect the description of `POST /notes`:

```nu
http post --content-type application/json http://127.0.0.1:3000/notes {text: 'buy milk'}
http get http://127.0.0.1:3000/notes
http get http://127.0.0.1:3000/openapi.json | get paths.'/notes'.post
```

Stop the server with Ctrl+C. Restarting it gives you an empty list again.
