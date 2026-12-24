# Feature layout
- Declare `mod notes;` for `src/notes/mod.rs`; re-export `NotesWorkflow` and `routes` there.
- Give each snake_case subfeature a `mod.rs` and a role, e.g. `revisions/store.rs`.
- Pair `http/handler.rs` and `http/router.rs` in `http/mod.rs`.
- Reserve `notes/router.rs` for composing child routers.
- Split stores/workflows one level: `workflow.rs` → `workflow/create.rs`, not `workflow/mod.rs`.
- Match declarations to files both ways; avoid symlinks and production `#[path]`.
- Limit `foli-lint.toml` exceptions to layout: use `[[structure.exceptions]]`,
  `path = "src/scalar.html"` and `reason = "Embedded API docs"`. Remove stale entries.
