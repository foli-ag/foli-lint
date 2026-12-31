# Feature layout
- Declare `mod notes;` for `src/notes/mod.rs`; re-export `Notes` and `routes` there.
- For a distinct capability, declare a snake_case subfeature in the feature’s `mod.rs`.
  For example, declare `mod revisions;` in `notes/mod.rs`, then `mod store;` in
  `notes/revisions/mod.rs` for `notes/revisions/store.rs`.
- Pair `http/handler.rs` and `http/router.rs` in `http/mod.rs`.
- Reserve `notes/router.rs` for composing child routers.
- Never split production code into `workflow/<topic>.rs` or `store/<topic>.rs`.
  Move internal methods back into the parent role file and remove obsolete `mod` declarations.
- Keep unit tests inline or use `#[cfg(test)] mod tests;` for a direct `tests.rs`
  under the role. A test-like filename alone doesn’t make a module test-only.
- Match declarations to files both ways; avoid symlinks and production `#[path]`.
- Limit `foli-lint.toml` exceptions to layout: use `[[structure.exceptions]]`,
  `path = "src/scalar.html"` and `reason = "Embedded API docs"`. Remove stale entries.
