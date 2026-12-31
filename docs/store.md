# Stores

A store runs queries for one feature. It borrows a connection or transaction from the caller. That’s what lets a [workflow](workflow.md#commit-related-changes-together) save a note and write an audit entry in the same transaction, even though different stores do the work.

## Borrow the caller’s connection

Here’s a store for a PostgreSQL version of the [notes API](anatomy.md):

```rust
// src/notes/store.rs
use sqlx::{PgConnection, PgTransaction};

pub(crate) trait NotesExt: AsMut<PgConnection> + Sized {
    fn notes(&mut self) -> NotesStore<'_, Self> {
        NotesStore(self)
    }
}

impl NotesExt for PgConnection {}
impl NotesExt for PgTransaction<'_> {}

pub(crate) struct NotesStore<'a, C>(&'a mut C);
```

With `NotesExt` in scope, the caller can write `connection.notes()` or `tx.notes()`. Both borrow the original handle. The store has one private field, a mutable borrow. A named field works just as well as a tuple field.

Pass settings to the operation that needs them. Keep the pool in the workflow or CLI command, which acquires the connection and decides when to begin, commit, or roll back. A store that commits on its own could save the note even if the audit write later fails.

If an operation needs a lock to survive until commit, expose it only on a transaction. You can put that method in `impl NotesStore<'_, PgTransaction<'_>>` or implement the extension trait only for transactions. Check the whole call path: a store borrowing a `PgConnection` might have received it through a transaction.

## Put the query in a file

A store method takes `&mut self`. Put the SQL in the same feature’s `sql/` directory and give SQLx a literal path relative to the package root.

```sql
-- src/notes/sql/insert.sql
INSERT INTO notes (body)
VALUES ($1)
RETURNING id, body AS text
```

```rust
// src/notes/store.rs
use super::model::Note;

impl<C: AsMut<PgConnection>> NotesStore<'_, C> {
    pub async fn insert(&mut self, text: &str) -> sqlx::Result<Note> {
        sqlx::query_file_as!(Note, "src/notes/sql/insert.sql", text)
            .fetch_one(self.0.as_mut())
            .await
    }
}
```

The [`Note` model](model.md#return-the-row-you-selected) matches the columns in `RETURNING`. The handler can return it as JSON without copying the fields.

Inline SQL, `query_scalar!`, and `query_file!` trigger `foli::store_query_file`, even when the statement returns nothing.

<a id="folistore_query_model"></a>

## Choose the result type

Count **columns, not rows**. A list of a thousand IDs is still a one-column result.

| Query result | SQLx macro |
| --- | --- |
| No columns, such as a delete without `RETURNING` | `query_file_scalar!` with `.execute(...)` |
| One column, such as a list of IDs | `query_file_scalar!` |
| Several columns, or a named struct with one field | `query_file_as!` |

For example, this statement doesn’t need a wrapper type:

```rust
sqlx::query_file_scalar!("src/notes/sql/delete.sql", id)
    .execute(self.0.as_mut())
    .await?;
```

For `query_file_as!`, define the result struct in **this feature’s** `model/mod.rs`. Imports, aliases, and re-exports are fine. A struct defined in `store.rs`, `http/model.rs`, or another feature isn’t. If several queries use types from an old `notes/model.rs`, you’ll get one finding at that file. Move it to `notes/model/mod.rs`.

For `query_file_scalar!`, foli-lint uses the code SQLx generates to tell whether the result has zero or one column. Calling `.execute()` alone doesn’t prove that. Remove old `allow` or `expect` attributes for `foli::store_query_model`. They can’t override the check.

## Follow the feature path

A reviewer should be able to find a query by reading the call. Start at `src/` and turn each feature directory into a method with exactly the same spelling.

| Store | Call |
| --- | --- |
| `src/notes/store.rs` | `tx.notes()` |
| `src/notes/revisions/store.rs` | `tx.notes().revisions()` |
| `src/account/deletion/store.rs` | `tx.account().deletion()` |
| `src/rate_limit/store.rs` | `tx.rate_limit()` |

For `notes/revisions`, expose `RevisionsExt::revisions` on the notes handle, not directly on the transaction. A local variable is fine:

```rust
let mut notes = tx.notes();
let revisions = notes.revisions();
```

A parent with no queries of its own can provide a handle just to group its children. Preserve any transaction restrictions through that handle. Adding a shortcut like `tx.revisions()` still breaks `foli::store_accessor` even if the full path works too.

## When the store grows

Keep one store and one matching extension trait per feature. Keep methods and private helpers in `store.rs`, not `store/<topic>.rs`. A proof type that only the store can construct can live beside it.

If the operations belong to a [named subfeature](structure.md#keep-a-method-or-add-a-subfeature), give it its own store and extension trait. Move its queries and projections with it: for example, `notes/revisions/sql/list.sql` and `notes/revisions/model/mod.rs`.

`foli::store_method` warns about async methods without `&mut self` and visible free functions that run queries. Put those operations on the store. Private helpers and conversions can stay separate.

In review, check what the types can’t tell you. Is a missing row different from a row containing `NULL`? Should a stale revision return a conflict rather than “not found”? If a write queues an email, save the job in the transaction and let a separate worker send it.
