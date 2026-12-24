# Domain models

A note has an ID and some text. The client supplies only the text. That’s a good reason to have two types: a [`CreateNote` request](http/model.md) and a `Note` in `model/mod.rs`.

Now suppose you replace the in-memory list with PostgreSQL. Do you need a third type just to read a note from a row? Usually not.

## Return the row you selected

If the query already produces the resource a client should see, use **one type** for the SQLx result, the JSON response, and the OpenAPI schema.

For example, the database might call the note text `body`. Rename the column in the query:

```sql
-- src/notes/sql/list.sql
SELECT id, body AS text
FROM notes
ORDER BY id
```

For a PostgreSQL `BIGINT` ID, the model looks like this:

```rust
// src/notes/model/mod.rs
#[derive(::serde::Serialize, ::utoipa::ToSchema)]
pub(crate) struct Note {
    /// Server-assigned identifier for this note.
    pub id: i64,
    /// Original text, including any surrounding whitespace.
    pub text: String,
}
```

The [store](store.md#folistore_query_model) uses `query_file_as!(Note, ...)`. The handler returns `Json<Vec<Note>>`. If you add pagination, wrap those same notes with a cursor. You don’t need a `NoteRow` and a `NoteResponse` with a conversion between them.

`foli::split_query_response_model` looks for conversions that only copy, rename, or reorder fields. A response that combines data with an authorization decision is different. For example, the workflow might decide whether the caller can edit a note. Keep that decision in Rust.

## Select only public fields

List the output columns in `SELECT` and `RETURNING`. With `SELECT *` or `RETURNING notes.*`, a future migration could change the result of a query you never edited. Name the final columns in every branch of a `UNION`, too.

A wildcard inside an intermediate query is different. Here the final result still names exactly what leaves the database:

```sql
WITH active AS (SELECT * FROM notes WHERE archived_at IS NULL)
SELECT id, body AS text FROM active;
```

`count(*)` and multiplication don’t expand the output columns either.

If `foli::model_hidden_fields` flags `#[serde(skip)]` or `#[serde(skip_serializing)]`, **remove the private column from the public query**. Removing the attribute instead could expose the value. Keep credentials, revision counters, and other private data in an internal result type. Internal types don’t need `Serialize` or `ToSchema`.

Conditional omission, such as `skip_serializing_if = "Option::is_none"`, is fine when the field is public whenever it has a value.

## Write methods you can test with ordinary values

A session can tell you whether it was active at a given instant. It doesn’t need to read the clock:

```rust
impl Personal {
    pub(super) fn active_at(&self, now: Timestamp) -> bool {
        self.authenticated_at() <= now && now < self.idle_until && now < self.expires_at
    }
}
```

Now you can test the exact instant a session expires. The caller can also choose when to read the clock, for example after it acquires a lock.

Pass data into the model. Let a [store](store.md) fetch it and a [workflow](workflow.md) coordinate the operation. SQLx value types and derives are fine here. Connections, queries, workflow calls, and HTTP types belong elsewhere.

Two warnings are worth a second look:

- **`foli::model_async`**: if a method needs `await`, is it fetching data or coordinating work? Move that part out. A signature imposed by an external trait is different.
- **`foli::model_free_function`**: if other modules call `active_version(&account)`, consider `account.active_version()`. Private helpers can stay. A rule about transitions between several states might fit better in `lifecycle.rs`.

Keep fields private when constructing the value requires a check. A model can accept a `VerifiedEmail` without being able to create one. Leave that constructor in the module that verified the address.

## Handwritten trait implementations

Keep derives and attributes on the types in `model/mod.rs`. If that’s all you need, stop there. For handwritten implementations, declare a private child module and move the implementation, not the type.

| What you’re writing | File |
| --- | --- |
| `Serialize`, `Deserialize`, or a custom field serializer | `model/serde.rs` |
| SQLx `Type`, `Encode`, `Decode`, or `FromRow` | `model/sqlx.rs` |
| Utoipa `ToSchema`, `PartialSchema`, or a custom schema builder | `model/utoipa.rs` |

For example, keep `Address` and its `FromStr` validation together in `model/mod.rs`. Declare `mod serde;` there and have `Deserialize` in `model/serde.rs` call that parser. An address then follows the same rules whether it came from JSON or the command line.
