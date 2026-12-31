# SQLx stores
- Borrow one private handle in `store.rs`: `struct NotesStore<'a, C>(&'a mut C);`.
- Expose `NotesExt::notes(&mut self)`; mirror directories: `tx.notes().revisions()`.
- Keep internal methods in `store.rs`. A named subfeature gets its own store,
  extension trait, `sql/` and local projections. Preserve transaction-only access through parents.
- Run async queries on `&mut self`; pass settings as arguments.
- Use literal feature SQL paths, never inline SQL or `query_file!`.
- Project multiple columns into this feature's `model/mod.rs` types:
  `query_file_as!(Note, "src/notes/sql/list.sql")`.
- Use `query_file_scalar!` for SQLx-proven zero or one output column, regardless of rows.
- Remove all `foli::store_query_model` allows and expects.
