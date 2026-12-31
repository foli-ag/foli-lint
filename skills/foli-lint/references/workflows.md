# Workflows
- Keep one struct in `workflow.rs`. Use the plural of the entity name: `Notes` for `Note`. Remove `foli::struct_in_workflow`.
- Keep internal methods in the same file. Give a separate workflow a named subfeature
  with its own `mod.rs` and `workflow.rs`, e.g. `notes/revisions/workflow.rs`.
- Count local, nested and inactive structs. Never suppress extras. Remove stale allowances.
- Build once in `state.rs`; return `state.notes.clone()` from `FromRef<AppState>::from_ref`.
- Reject `text.trim().is_empty()` before locking; store the original text.
- Assign `notes.len() as u64 + 1` and append under one write lock (append-only).
- Authorize and manage transactions here; propagate `tx.commit().await?`.
- Justify a structless file above the parent's `mod workflow;` only:
  `#[cfg_attr(foli_lint, allow(foli::missing_workflow, reason = "Extends Notes"))]`.
