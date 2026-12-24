# `model/mod.rs` — proposed rules

Define the feature's domain types, SQL projections, constants and domain methods in `model/mod.rs`. Keep the feature root `mod.rs` for composition and re-exports. Omit `model/` entirely if the feature has no models.

```text
account/
├── mod.rs
└── model/
    ├── mod.rs      # Types, derives, attributes and domain methods
    ├── serde.rs    # Handwritten serialization and deserialization
    ├── sqlx.rs     # Handwritten database type mappings
    └── utoipa.rs   # Handwritten schema definitions
```

Declare only the child modules needed with private `mod` declarations in `model/mod.rs`. A feature using only derives needs just `model/mod.rs`. The child modules implement behavior for the same types; they do not declare parallel models.

Scope: production code in the feature’s `model/` directory. The shared-model rules also check how stores and HTTP adapters use those types. A shared projection is a SQLx query result type serialized as an HTTP resource, including an item inside a collection or response envelope. Derives alone do not establish that a type is shared. Keep HTTP-specific inputs and transport wrappers in `http/model.rs`, not copies of query results. The [store rules](store.md#folistore_query_model) check the target of `query_file_as!` at the query site.

## Proposed errors

### Handwritten framework implementations

Keep derives and their attributes (`#[serde(...)]`, `#[sqlx(...)]`, `#[schema(...)]`) on the model. Put handwritten implementations and framework-specific helpers in the matching child module.

| Rule (deny) | Examples | Required file |
| --- | --- | --- |
| `foli::model_serde_implementation` | `Serialize`, `Deserialize`, custom field serializers | `model/serde.rs` |
| `foli::model_sqlx_implementation` | `Type`, `Encode`, `Decode`, `FromRow` | `model/sqlx.rs` |
| `foli::model_utoipa_implementation` | `ToSchema`, `PartialSchema`, custom schema builders | `model/utoipa.rs` |

Resolve the trait or attribute callback and the model it belongs to, including through aliases. Ignore generated implementations. Point to misplaced handwritten code and suggest moving it, not the model, to the required file. For example, keep `Address` and its `FromStr` validation in `model/mod.rs`; put its custom `Deserialize` implementation in `model/serde.rs` and delegate parsing to `FromStr`. SQL queries still belong in the store.

### `foli::split_query_response_model`

When a query supplies an API resource, use **one Rust type** in the feature's `model/mod.rs` for the SQLx projection, serialized response and Utoipa schema. Shape the result in SQL with explicit columns, aliases, casts or aggregation. Do not introduce a database row type and a parallel API type just to rename, reorder or copy fields.

```sql
-- sql/list.sql
SELECT display_name AS name, sign_in_enabled
FROM accounts
WHERE organization_id = $1
```

```rust
// model/mod.rs
#[derive(::serde::Serialize, ::utoipa::ToSchema)]
pub(crate) struct AccountSummary {
    pub name: String,
    pub sign_in_enabled: bool,
}
```

The store uses `query_file_as!(AccountSummary, ...)`, the handler returns `Json<Vec<AccountSummary>>` and OpenAPI describes the same `AccountSummary`. A pagination envelope may add a cursor, but its items are still `AccountSummary`.

**Diagnostic:** Trace resolved `From` and `Into` implementations, struct literals and iterator mappings through collections and nested response wrappers. When the conversion only copies, renames or reorders fields, point to both declarations and suggest SQL aliases and a shared type. Treat known lossless timestamp conversions as copies. Similar names, matching fields or an opaque `.into()` call alone are not evidence of duplication.

**Boundary:** Internal queries, such as a password verifier lookup, do not need `Serialize` or `ToSchema`. Never expose an internal row to eliminate a mapping. Select only the fields the caller may see. Keep authorization and business decisions in Rust; a response computed from those decisions is not a duplicate SQL projection.

### `foli::model_explicit_projection` — deny

Require the SQL that produces a shared projection to name its output columns. Reject `SELECT *`, `SELECT a.*`, `RETURNING *` and qualified equivalents in the final result. Point to the wildcard and suggest listing the public fields so that adding a database column cannot silently change the projection.

```sql
-- Rejected: the final result expands every column.
SELECT a.* FROM accounts AS a;

-- Allowed: only the named fields reach the response.
WITH active AS (SELECT * FROM accounts WHERE enabled)
SELECT display_name AS name, sign_in_enabled FROM active;
```

Inspect SQL result expressions, not raw asterisks. Intermediate CTEs, `count(*)` and multiplication are not output wildcards. For a `UNION`, check every branch supplying the final result.

### `foli::model_hidden_fields` — deny

Reject fields unconditionally excluded from serialization with `#[serde(skip)]` or `#[serde(skip_serializing)]` on a shared projection. Report the field and the query that selects it. Suggest omitting the column from the public projection, **not** deleting the attribute and exposing the field.

If a store needs a revision or a credential for an internal decision, keep it in an internal type. This rule does not apply to internal-only models, `skip_deserializing` or conditional omission such as `skip_serializing_if = "Option::is_none"`.

### `foli::model_database_access`

Reject SQL queries, database handles and calls to store accessors or persistence methods. Move the query to `store.rs` and pass the resulting values to the model. Allow SQLx data types and derives such as `sqlx::types::Json`, `jiff_sqlx::Timestamp` and `sqlx::Type`.

Resolve the referenced item, not just its module. For example, the challenge model may re-export `VerifiedEmail` from `store.rs` because only the verifier should construct that proof.

### `foli::model_orchestration`

Reject workflow instances, workflow calls and direct use of HTTP handlers, extractors, response types or feature `http` DTOs. Move coordination to `workflow.rs` and HTTP mapping to `http/`. Do not infer the layer from a name like `Request`, `Transaction` or `Status`. Serde and `utoipa::ToSchema` derives alone do not make a domain type an HTTP DTO.

### `foli::model_clock`

Reject direct wall-clock reads such as `Timestamp::now()` and `SystemTime::now()`. The caller decides when to sample time and passes the instant into the rule. For example, a store may need to acquire a lock before reading the clock.

```rust
// session/model/mod.rs
impl Personal {
    pub(super) fn active_at(&self, now: Timestamp) -> bool {
        self.authenticated_at() <= now && now < self.idle_until && now < self.expires_at
    }
}
```

## Proposed warnings

### `foli::model_async`

Flag handwritten `async fn` and async blocks. If a method loads data, send that work to the store. If it coordinates operations, move it to the workflow. Do not flag generated implementations or signatures required by an external trait. Async syntax is a review signal, not proof of I/O.

### `foli::model_free_function`

Flag free functions visible outside the module. Prefer `Account::active_version(&self)` over `active_version(&Account)` and `Address::from_str` over a standalone parser. Allow private helpers and framework callbacks visible only within `model/`. If a rule governs a lifecycle rather than one value, consider `lifecycle.rs` instead of inventing a utility struct.

## Review guidance

- Keep fields private when construction guarantees an invariant. Do not require private fields on every SQL row projection.
- Keep a proof's constructor in the module that verifies it. A model may consume a proof without being able to mint one.
- Prefer typed identifiers for entities. A raw UUID can also represent a revision, so do not forbid UUIDs by type alone.

## Acceptance cases

| Example | Expected result |
| --- | --- |
| Derives and attributes in `model/mod.rs`, no child files | Pass |
| `Address` in `model/mod.rs` and its custom `Deserialize` in `model/serde.rs` | Pass |
| Manual `Serialize` in `model/mod.rs` | `model_serde_implementation` |
| Manual `Decode` in `store.rs` for a model | `model_sqlx_implementation` |
| Manual `PartialSchema` in `model/mod.rs` | `model_utoipa_implementation` |
| SQLx and Utoipa use the same `AccountSummary` inside a page | Pass |
| `AccountRow` copied into `AccountResponse` solely to rename fields | `split_query_response_model` |
| An iterator maps rows into response copies with only a known lossless timestamp conversion | `split_query_response_model` |
| Password status combines enrollment, authentication freshness and policy | Pass |
| Shared projection from `SELECT a.*` or `RETURNING *` | `model_explicit_projection` |
| Intermediate `RETURNING *` in a CTE with explicit final columns | Pass |
| Shared projection with `#[serde(skip)] revision: i64` | `model_hidden_fields` |
| Shared optional field omitted only when `None` | Pass |
| An internal credential lookup without serialization or schema derives | Pass |
| `Account`, `AccountVersion` and their methods in one file | Pass |
| A row with `sqlx::types::Json` and a SQLx timestamp | Pass |
| A model accepts a `VerifiedEmail` proof | Pass |
| A model accepts `&mut PgConnection` or calls `tx.account()` | `model_database_access` |
| A domain enum derives `Serialize` and `ToSchema` | Pass |
| A model implements Axum `IntoResponse` or calls a workflow | `model_orchestration` |
| `active_at(now)` reads its argument | Pass |
| `active()` calls `Timestamp::now()` | `model_clock` |
| An inherent async constructor | `model_async` |
| `pub(crate) fn active_version(account: &Account)` | `model_free_function` |
