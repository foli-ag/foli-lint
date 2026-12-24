# Anatomy of an Axum app

Axum gives you routing and extraction, then leaves the rest to you. foli-lint fills that gap: each kind of code has **one job and one file**. This page introduces every piece, what it owns and what it must leave to others.

## Follow a request

```text
request
  → router      which operation is this?
  → extractor   who is asking, and is the input valid?
  → handler     call the use case, choose the response
  → workflow    decide, and own the transaction
  → store       run the SQL
  → model       the values and rules everyone shares
```

Dependencies point down this list. A store never builds an HTTP response, and a handler never opens a transaction. Failures travel back up: a domain error becomes an HTTP problem at the edge.

## See it on disk

A **feature** is a directory named after something your application does. It contains only the files it needs, and it can contain smaller features with the same layout.

```text
src/
├── main.rs            start the process
├── lib.rs             declare the features
├── state.rs           build the shared dependencies
├── router.rs          assemble the features into one API
├── open_api.rs        connect routes to their documentation
└── notes/
    ├── mod.rs         declare the parts, re-export the public ones
    ├── workflow.rs    use cases
    ├── store.rs       database operations
    ├── sql/           one file per query
    ├── model/mod.rs   domain types and rules
    ├── error.rs       what can go wrong
    └── http/
        ├── router.rs      register the operations
        ├── extractor.rs   read and check the request
        ├── handler.rs     translate between HTTP and use cases
        ├── model.rs       request and response bodies
        ├── response.rs    cookies, headers and redirects
        └── error.rs       what clients learn about a failure
```

See [project structure](structure.md) for every allowed file and how to document an exception.

## The HTTP layer

### Router

**Owns:** the list of operations a feature exposes, each registered together with its OpenAPI description.

**Leaves to others:** binding application state, which happens once in `src/router.rs`.

```rust
pub fn routes<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    NotesWorkflow: FromRef<S>,
{
    route!(Notes, handler::create_note).merge(route!(Notes, handler::list_notes))
}
```

A route can't be served without being documented, and an annotated handler can't be forgotten. [Router rules](http/router.md)

### Extractor

**Owns:** turning parts of a request into typed inputs or proofs, such as "this caller is signed in".

**Leaves to others:** database access, and the final authorization check inside the workflow.

It asks only for the dependency it needs, never the whole application state, and it rejects with a typed problem instead of a bare status code. [Extractor rules](http/extractor.md)

### Handler

**Owns:** the translation. Take typed inputs, call one use case, return a typed response.

**Leaves to others:** SQL, transactions and building workflows.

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

The signature is the contract: body, success status and failures are all visible in the types. [Handler rules](http/handler.md)

### HTTP model

**Owns:** request bodies, path and query parameters, and response shapes that exist only for HTTP.

**Leaves to others:** resources read from the database, which belong to the domain model.

```rust
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateNote {
    /// Text to save. Include at least one non-whitespace character.
    pub(super) text: String,
}
```

A misspelled field is rejected instead of silently ignored. [HTTP model rules](http/model.md)

### Response

**Owns:** successes that carry more than a body, such as setting a cookie or redirecting.

**Leaves to others:** ordinary successes. `Json<T>`, `Created<T>`, `Accepted<T>` and `NoContent` already cover those. [Response rules](http/response.md)

### HTTP error

**Owns:** what a client may learn about a failure: the status, the public text and the mapping from each domain error.

**Leaves to others:** private causes, which are kept for diagnosis and never shown to the client.

```rust
#[derive(Problem)]
pub(crate) enum CreateNoteError {
    #[response(status = 422, description = "Note text must not be blank")]
    EmptyText,
}
```

[Error rules](error.md)

## The domain

### Workflow

**Owns:** a use case from start to finish, including authorization and the transaction.

**Leaves to others:** SQL, which it calls through stores.

```rust
pub async fn create(&self, text: &str) -> sqlx::Result<Note> {
    let mut tx = self.pool.begin().await?;
    let note = tx.notes().insert(text).await?;
    tx.commit().await?;
    Ok(note)
}
```

Read the workflow to learn what the application does and what commits together. Each `workflow.rs` declares exactly one struct. [Workflow rules](workflow.md)

### Store

**Owns:** database operations for one feature.

**Leaves to others:** opening connections and committing. It borrows the caller's transaction, so several stores can take part in the same one.

```rust
pub(crate) trait NotesExt: AsMut<PgConnection> + Sized {
    fn notes(&mut self) -> NotesStore<'_, Self> {
        NotesStore(self)
    }
}

impl NotesExt for PgTransaction<'_> {}

pub(crate) struct NotesStore<'a, C>(&'a mut C);

impl NotesStore<'_, PgTransaction<'_>> {
    pub async fn insert(&mut self, text: &str) -> sqlx::Result<Note> {
        sqlx::query_file_as!(Note, "src/notes/sql/insert.sql", text)
            .fetch_one(&mut **self.0)
            .await
    }
}
```

The path mirrors the directories: `src/account/deletion/store.rs` is reached with `tx.account().deletion()`. Queries live in the feature's `sql/` directory. [Store rules](store.md)

### Model

**Owns:** domain types and the rules that need nothing but their values.

**Leaves to others:** the database, HTTP and the clock. A rule that depends on time receives `now` as an argument.

When a query supplies an API resource, one type serves the SQL result, the JSON and the schema, so they can't drift apart. [Model rules](model.md)

### Domain error

**Owns:** what went wrong, in the vocabulary of the feature.

**Leaves to others:** HTTP statuses. The same `NotFound` may be a 404 on one endpoint and a 401 on another, and only the HTTP layer knows which. [Error rules](error.md)

### Less common parts

| File | Owns |
| --- | --- |
| `proof.rs` | Values that prove a check happened, such as a verified email |
| `lifecycle.rs` | State transitions |
| `cli.rs` | Commands that run a feature without HTTP |
| `<feature>/router.rs` | Merging the routers of subfeatures |

## The application root

| File | Owns |
| --- | --- |
| `main.rs` | Starting the process |
| `lib.rs` | Declaring the features |
| `state.rs` | Building workflows once and handing each handler only the one it needs, through `FromRef` |
| `router.rs` | Merging feature routers, binding the state and serving the OpenAPI document |
| `open_api.rs` | The shared `route!` macro and the sections of the API documentation |
| `config.rs` | Configuration |
| `diagnostics.rs` | Logging and tracing |

For a complete, working example, read [notes-api](https://github.com/foli-ag/foli-lint/tree/main/examples/notes-api).
