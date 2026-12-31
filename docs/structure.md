# Project structure

Start with a directory for the feature you’re adding. A notes feature goes in `src/notes/`. Declare `mod notes;` in the crate root and put the feature’s module declarations and re-exports in `src/notes/mod.rs`.

Create only the files you need. The [notes API](anatomy.md) has no `store.rs` because it keeps its notes in memory. An audit log might need a store but no HTTP endpoints.

## Application root

The root connects features to each other and starts the application.

```text
src/
├── lib.rs           Declare features and expose the application
├── main.rs          Start the server
├── config.rs        Read configuration
├── diagnostics.rs   Set up logging and tracing
├── state.rs         Build the dependencies shared by requests
├── router.rs        Merge feature routers and supply shared state
├── open_api.rs      Define route! and the API sections
└── notes/           One directory per feature
```

You don’t need both `lib.rs` and `main.rs`. The entry points depend on the targets in `Cargo.toml`. If you choose a nonstandard path, you may also need a [layout exception](#layout-exceptions).

## Feature and subfeature layout

Use this as a map, not a list of files to create:

```text
notes/
├── mod.rs           Declare modules and re-export public items
├── workflow.rs      Coordinate a use case
├── store.rs         Run database operations
├── sql/
│   └── <query>.sql
├── model/
│   ├── mod.rs       Define domain types and methods
│   ├── serde.rs     Write custom serialization
│   ├── sqlx.rs      Map database types
│   └── utoipa.rs    Describe custom schemas
├── error.rs         Describe domain failures
├── lifecycle.rs     Define state transitions
├── proof.rs         Represent checks that have already passed
├── cli.rs           Run the feature from the command line
├── router.rs        Merge subfeature routers
├── http/
│   ├── mod.rs
│   ├── router.rs     Register this feature’s endpoints
│   ├── handler.rs    Call workflows and return responses
│   ├── extractor.rs  Read and check request inputs
│   ├── model.rs      Define HTTP payloads and parameters
│   ├── response.rs   Set headers, cookies, or redirects
│   └── error.rs      Explain failures to clients
└── revisions/        A subfeature with the same layout
    ├── mod.rs
    ├── workflow.rs
    ├── store.rs
    └── sql/
        └── list.sql
```

Each feature needs `mod.rs` and at least one of the roles above or a subfeature. Use `snake_case` for directory names. Names like `workflow`, `store`, `model`, and `http` have specific meanings, so you can’t reuse them as feature names.

Both `model/` and `http/` need their own `mod.rs` and accept only the files shown. If you add `http/handler.rs`, add `http/router.rs` too, and vice versa. A feature’s top-level `router.rs` merges subfeatures; it can’t register the feature’s own operations in place of `http/router.rs`.

## Keep a method or add a subfeature?

`foli::project_structure` rejects production files like `notes/workflow/create.rs` and `notes/store/list.rs`. Remove the old files and their `mod` declarations. Where the code goes depends on what it does:

- **An operation on notes** stays in `notes/workflow.rs` or `notes/store.rs`, including its private helpers. For example, put the `list` method on the notes store and its query in `notes/sql/list.sql`.
- **A distinct capability**, such as revision history, gets a named subfeature. Declare `mod revisions;` in `notes/mod.rs`. In `notes/revisions/mod.rs`, declare just the roles it needs, such as `mod workflow;` and `mod store;`. Its [workflow](workflow.md) lives in `notes/revisions/workflow.rs`. Its [store](store.md#follow-the-feature-path) lives in `notes/revisions/store.rs`, uses `notes/revisions/sql/`, and is reached through `tx.notes().revisions()`.

Keep one `snake_case.sql` file per query in the owning feature’s `sql/` directory.

## Test modules

For unit tests, use an inline `#[cfg(test)] mod tests { … }` or declare `#[cfg(test)] mod tests;` in the role file. For example, the latter in `notes/store.rs` loads `notes/store/tests.rs`. Direct `snake_case.rs` files under `workflow/` and `store/` must be test-only. Naming a file `tests.rs` or gating it on a Cargo feature isn’t enough.

## When a file looks right but still fails

`foli::project_structure` reads your app’s entire `src/` tree. A forgotten `helpers.rs` can fail the check even if Rust never opens it. The check also works in reverse: every external module declaration must point to a file in the right place.

After a move, update the parent’s `mod` declarations and remove the old files. Conditional declarations count even when their features are disabled. Keep symlinks and special files out of `src/`. Production `#[path]` redirects aren’t a way around the layout; the checker recognizes specific `#[cfg(test)]` links into `test/private/`.

## Layout exceptions

For an asset or adapter that doesn’t fit this layout, add an entry to `foli-lint.toml` beside your app’s `Cargo.toml`. Pick the narrowest path that covers it and explain why it belongs there.

```toml
[[structure.exceptions]]
path = "src/challenge/mailer.rs"
reason = "The challenge feature sends email through a dedicated delivery adapter."
```

Paths start with `src/` and use `/` as the separator.

| Pattern | What it covers |
| --- | --- |
| `src/scalar.html` | One file |
| `src/browser/*.rs` | Rust files directly inside `browser/` |
| `src/account/*/cleanup.rs` | Exactly one directory between `account/` and `cleanup.rs` |
| `src/account/**/cleanup.rs` | Any number of directories, including zero |
| `src/rabbitmq/` | That directory and everything below it |
| `src/**/adapters/` | Every `adapters/` subtree under `src/` |

An exception for a file doesn’t cover its neighbors. Module declarations, workflow rules, and compiler checks still apply. Remove the entry when the path no longer needs it. A blank reason or an unused exception is an error.
