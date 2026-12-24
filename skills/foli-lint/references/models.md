# Shared models
- Move `notes/model.rs` to `notes/model/mod.rs`; keep derives and methods there.
- Reuse `Note` for SQLx, JSON and OpenAPI: `#[derive(Clone, Serialize, ToSchema)]`.
- Match IDs to storage: `u64` in memory, `i64` for PostgreSQL `BIGINT`.
- Name public columns: `SELECT id, body AS text FROM notes ORDER BY id`.
- List `RETURNING` columns too. Omit private revisions instead of using `serde(skip)`.
- Keep methods synchronous and free of I/O. Pass `jiff::Timestamp` to `note.is_expired(now)`.
- Put handwritten adapters in private `model/{serde,sqlx,utoipa}.rs` modules.
