# `store.rs` — proposed rules

A feature owns one store. The caller supplies the database connection or transaction and decides when to commit. The store applies domain rules, runs queries and takes locks through that borrow.

```rust
// account/store.rs
pub(crate) trait AccountExt: AsMut<PgConnection> + Sized {
    fn account(&mut self) -> AccountStore<'_, Self> {
        AccountStore { connection: self }
    }
}

impl AccountExt for PgConnection {}
impl AccountExt for PgTransaction<'_> {}

pub(crate) struct AccountStore<'a, C> {
    connection: &'a mut C,
}
```

Check the store declaration and accessor once per feature, starting at `store.rs`. Check operations in that module and its children, such as `store/sign_in.rs`. Do not require another store in a child module. Exclude test-only code and generated implementations.

## Proposed errors

### `foli::store_borrowed_db`

Require the store's only field to be a private mutable borrow of a connection or transaction. Accept named and tuple fields, including a generic `&mut C` whose database capability is established by the implementations. Reject owned handles, pools, application state and stored settings. Suggest passing settings to the operation instead.

Apply this check to the store, not every struct in the file. A proof such as `VerifiedEmail` can belong beside the operation that alone may construct it.

### `foli::store_transaction_boundary`

Reject acquiring a connection, starting a transaction, committing or rolling back inside a store. Point to the call and suggest moving it to the workflow or CLI, then calling the store through the borrowed handle. Resolve the database API rather than matching method names such as `begin` or `commit` alone.

### `foli::store_query_file`

Keep SQL in files, including scalar queries. Reject inline SQLx queries (including `query_scalar!`) and `query_file!`. Resolve the query path relative to the crate and require it to stay within the owning feature's `sql/` directory.

For example, `account/passkey/store/sign_in.rs` uses `account/passkey/sql/`, not `account/passkey/store/sql/`. Check the resolved macro and its file argument even when the statement has no output columns.

### `foli::store_query_model`

Use `query_file_as!` for multi-column results. Whenever you choose `query_file_as!`, even for one column, the struct must be defined in the feature's `model/mod.rs`. Resolve the definition through imports, aliases and re-exports. A struct declared in `store.rs`, a child store module or `http/model.rs` is not a valid projection. Suggest moving the projection to the feature's `model/mod.rs`.

```rust
// account/password/store.rs — Candidate is defined in account/password/model/mod.rs
sqlx::query_file_as!(Candidate, "src/account/password/sql/candidate.sql", address.as_str())
    .fetch_optional(&mut *self.0)
    .await?
```

When the resolved struct lives in the same feature's legacy `model.rs`, the typed check reports one error at that file, even if several queries or store modules use different structs from it. Move `src/account/password/model.rs` to `src/account/password/model/mod.rs`, for example. Projections from another feature or the wrong module still get an error at each query.

For **zero or one output column**, use `query_file_scalar!` without an exception. Remove any `allow(foli::store_query_model, ...)`, including old statement-local exceptions. Neither `allow` nor `expect` may bypass the projection check.

```rust
sqlx::query_file_scalar!("src/account/password/sql/expire.sql")
    .execute(&mut *self.0)
    .await?;
```

A one-column query can return many rows. No wrapper struct or attribute is required:

```rust
let removed = sqlx::query_file_scalar!("src/federation/sql/clean.sql", i64::from(batch.get()))
    .fetch_one(&mut *self.connection)
    .await?;
```

SQLx 0.9 selects the generated constructor from its result metadata. The typed check resolves that constructor: `query_with_result` means no output, and `query_scalar_with_result` proves one scalar column. An unknown constructor proves neither and fails the check. SQLx itself rejects a multi-column scalar query. SQL text, row count and a call to `.execute()` are not evidence of column count.

### `foli::store_accessor` — deny

Require one `FooStore` and a matching `FooExt` with one mutable accessor `fn foo(&mut self) -> FooStore<…>`. The **entire accessor path** must mirror the store's feature directories. Strip `src/` and `/store.rs`, then turn each remaining directory into one method call, in order. Use the directory spelling exactly; do not infer plurals.

| Store definition | Required access path |
| --- | --- |
| `src/account/store.rs` | `tx.account()` |
| `src/account/deletion/store.rs` | `tx.account().deletion()` |
| `src/organization/membership/store.rs` | `tx.organization().membership()` |
| `src/rate_limit/store.rs` | `tx.rate_limit()` |

For example, `DeletionExt` should expose `deletion()` on the account handle, not directly on the transaction. The workflow would read:

```rust
let mut tx = self.sessions.pool.begin().await?;
let deadline = tx.account().deletion().request(owner, &self.sessions.lifetimes, self.recovery_days).await?;
tx.commit().await?;
```

```text
error[foli::store_accessor]: `tx.deletion()` skips the `account` feature
  = note: `DeletionStore` is defined in src/account/deletion/store.rs
  = help: expose `deletion()` on the account handle and use `tx.account().deletion()`
```

Check resolved receiver and return types at each step, not the variable name `tx` or the text of a call chain. Accept `let mut account = tx.account(); account.deletion()` and ignore unrelated methods with the same names. Reject shortcuts even if a correct path also exists. Child implementation files such as `account/passkey/store/sign_in.rs` add no accessor segments.

Accept default trait methods and explicit implementations. The two `AccountExt` implementations above count as one accessor. Preserve the underlying handle's capabilities through each parent: a transaction-only child must not become available through a plain connection. A parent without its own persistence operations can provide a namespace handle instead of a store.

Allow connection-only, transaction-only and dual accessors. Choose the narrowest API that preserves the operation's guarantees. `ChallengeExt` deliberately exposes only a transaction accessor even though its store borrows a connection. Do not infer the allowed callers from the field type.

## Proposed warnings

### `foli::store_method`

Flag async operations on the store that do not take `&mut self`, and visible free functions that execute persistence queries. Suggest moving the operation onto the store. Allow specialized implementations for different handles, private helpers, proof methods and conversions.

## Review guidance, not automatic failures

- If a lock must survive a statement, can the operation be called without a transaction? Check the actual call path: a `PgConnection` borrow may come from a transaction.
- Does the operation use other features' stores rather than querying their tables? Are audit writes and recorded rejections part of the same transaction?
- Are proof constructors restricted to the verifying module? Do revision-guarded edits distinguish `Conflict` from `NotFound`?
- Keep HTTP response construction and mail publication outside stores. Persisting a mail job in the transaction is not publishing it.
- When reading scalar results, preserve the distinction between no row and a nullable value.

## Acceptance cases

| Example | Expected result |
| --- | --- |
| `AccountStore` above, one accessor implemented for both handles | Pass |
| `tx.account().deletion()` or `account.deletion()` on a bound account handle | Pass |
| `tx.deletion()` or `tx.organization().deletion()` returning the account deletion store | `store_accessor`: expected `tx.account().deletion()` |
| `query_file_as!` targeting a store-local struct | `store_query_model` |
| `query_file_as!` targeting a one-field struct from the feature's `model/mod.rs` | Pass |
| Multiple `query_file_as!` projections from this feature's `model.rs` | One `store_query_model` at `model.rs` |
| Zero- or one-column `query_file_scalar!` in the feature's `sql/` | Pass without an exception |
| Obsolete `store_query_model` allow on a scalar query | Remove the exception |
| Zero-output `query_file!` or inline `query_scalar!` | `store_query_file` |
| Unproven scalar output or multiple result columns | Reject via `store_query_model` or SQLx compilation error |
| `PasswordStore<'a, C>(&'a mut C)` with handle-specific methods | Pass |
| Transaction-only `ChallengeExt` and a separate proof struct | Pass |
| A second store for an entity within the same feature | `store_accessor`: use the existing store or split out a subfeature |
| Store holds a pool or a settings field | `store_borrowed_db` |
| Child module opens a transaction | `store_transaction_boundary` |
| Child module runs a query from a sibling feature's `sql/` | `store_query_file` |
| Async store operation takes `&self` | `store_method` |
