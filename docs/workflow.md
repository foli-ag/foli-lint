# Workflows

If creating a note also writes an audit entry, should the note survive if the audit write fails? The workflow is where you make that decision.

Put the use case in `workflow.rs`. Check that the caller can still perform the action, call the [stores](store.md), and decide what to commit. That way an HTTP request and a CLI command can use the same operation.

## Commit related changes together

Once you’ve validated the text, a database-backed version of the [notes API](anatomy.md) could save a note and record its creation like this:

```rust
pub async fn create(&self, text: &str) -> sqlx::Result<Note> {
    let mut tx = self.pool.begin().await?;
    let note = tx.notes().insert(text).await?;
    tx.audit().note_created(note.id).await?;
    tx.commit().await?;
    Ok(note)
}
```

Both stores borrow the same transaction. If the audit write fails, the workflow returns before it commits. If the commit itself fails, `?` propagates the failure instead of telling the client the note was saved.

Sometimes a rejection **must** leave a record. If a failed sign-in counts toward an attempt limit, commit the attempt before returning the rejection. Test that case separately.

## One struct per workflow

Define one struct in `workflow.rs`. It holds whatever the use case needs, for example:

```rust
// src/notes/workflow.rs
#[derive(Clone)]
pub(crate) struct Notes {
    pool: PgPool,
}
```

Use the plural of the entity name for the workflow: `Note` is one note, and `Notes` creates and lists notes. This is a naming convention, not a lint requirement. Construct the workflow in `src/state.rs` and [give it to the handler through `FromRef`](http/handler.md#extract-the-workflow).

Keep internal methods on `Notes` in `notes/workflow.rs`, not in `notes/workflow/create.rs`. If you see `foli::multiple_workflows`, move value types to [`model/mod.rs`](model.md). Give a different workflow a [named subfeature](structure.md#keep-a-method-or-add-a-subfeature) with its own `mod.rs` and `workflow.rs`.

The source check counts every struct you write in the file, including local and nested structs and those in mutually exclusive `cfg` branches. It doesn’t expand macros. You can’t suppress extra structs or select one with the old `foli::struct_in_workflow` marker. Remove that marker and any empty `cfg_attr` wrapper.

## When there’s no workflow struct

If the feature has no use cases, leave out `workflow.rs`. A file with functions but no struct triggers `foli::missing_workflow`, even if you haven’t declared the module yet.

If the file deliberately adds methods to another workflow, explain that on the parent’s `mod workflow;` declaration:

```rust
// src/notes/revisions/mod.rs
#[cfg_attr(
    foli_lint,
    allow(
        foli::missing_workflow,
        reason = "Revision history adds methods to the parent Notes workflow"
    )
)]
mod workflow;
```

[Declare the guard for stable Rust](architecture.md#stable-rust-and-exceptions). The source checker also understands a direct `allow`. Use one nonblank reason string at the end of the list. An `expect`, an inner attribute, or an exception on an inline or redirected module won’t work. Duplicate exceptions are errors. Remove the exception as soon as the file defines its own struct.
