# Project structure — proposed rule

## `foli::project_structure` — deny

A developer should be able to predict where a file lives from its responsibility. Check the filesystem, not just compiled modules: a forgotten `helpers.rs` should fail even if nothing imports it. Enforce one layout per role. **Optional means the file may be absent, not that it may be renamed.**

Start with `src/` in application crates selected by the project. Do not apply the Axum layout to every library in the workspace. Tests outside `src/`, migrations, generated build output and local state have separate owners.

## Application root

```text
src/
├── lib.rs              # Application composition
├── main.rs             # Binary entry point
├── config.rs
├── diagnostics.rs
├── open_api.rs
├── router.rs           # Assemble feature routers and shared layers
├── state.rs
└── <feature>/          # Repeat for each feature
```

Only require the configured crate entry points. Other root files are optional. Register project-specific infrastructure and assets in the project's lint configuration, not as universal feature names. For example, `src/scalar.html` admits one asset, `src/browser/*.rs` admits Rust files directly under `browser/`, and `src/rabbitmq/` admits the entire adapter tree.

## Feature and subfeature layout

```text
<feature>/
├── mod.rs              # Required module entry point
├── workflow.rs         # Use cases
├── workflow/           # Optional implementation split; requires workflow.rs
│   └── <topic>.rs
├── store.rs            # Persistence interface
├── store/              # Optional implementation split; requires store.rs
│   └── <topic>.rs
├── sql/
│   └── <query>.sql
├── model/
│   ├── mod.rs          # Types, derives and domain methods
│   ├── serde.rs
│   ├── sqlx.rs
│   └── utoipa.rs
├── error.rs            # Domain failures
├── lifecycle.rs        # State transitions
├── proof.rs            # Domain proofs
├── cli.rs              # Feature commands
├── router.rs           # Compose subfeature routers only
├── http/
│   ├── mod.rs
│   ├── router.rs       # Register this feature's operations
│   ├── handler.rs
│   ├── extractor.rs
│   ├── model.rs        # HTTP-specific payloads and parameters
│   ├── response.rs
│   └── error.rs        # HTTP problems
└── <subfeature>/       # Repeat the same feature layout recursively
```

- Create only the roles the feature needs. `audit/` can have a store without a workflow; a feature with no HTTP operations needs no router. Do not generate empty files to satisfy the lint.
- A feature or subfeature is a declared, snake_case directory with `mod.rs` and at least one feature role or subfeature. A loose `account/deletion.rs` is not a subfeature. Reserve the role names above; never reinterpret an invalid `http/`, `model/`, `sql/`, `store/` or `workflow/` subtree as a feature.
- Treat `http/` and `model/` as closed directories. Require `mod.rs` when present. A feature with local HTTP operations needs both `http/handler.rs` and `http/router.rs`. A parent `router.rs` is not a substitute. See [router registration](http/router.md).
- `workflow/` and `store/` contain one level of snake_case Rust files declared by the corresponding sibling `workflow.rs` or `store.rs`. They are not subfeatures. For example, `account/passkey/store/sign_in.rs` adds no segment to the [store accessor](store.md). Reject `store/mod.rs` and `workflow/mod.rs`.
- `sql/` contains only snake_case `.sql` files, directly under the feature. A split store still uses the feature's `sql/`, never `store/sql/`.
- Check module declarations in both directions. Report a source file with no owning module declaration, and a declaration resolving outside its role. Account for conditional declarations; a disabled feature is not an orphan. Allow `#[cfg(test)]` links to `test/private/`, not production `#[path]` redirects that bypass the layout.

## Exceptions and diagnostics

Configure exceptions by exact file, glob or directory. Each entry requires a nonblank reason. Paths are relative to the project root and use `/` as the separator.

```toml
[[structure.exceptions]]
path = "src/challenge/mailer.rs"
reason = "Dedicated delivery adapter for email challenges"

[[structure.exceptions]]
path = "src/account/*/cleanup.rs"
reason = "Account subfeatures own their cleanup jobs"

[[structure.exceptions]]
path = "src/rabbitmq/"
reason = "Broker infrastructure follows its own module layout"
```

| Pattern | Scope |
| --- | --- |
| `src/challenge/mailer.rs` | Only this file, not `src/session/mailer.rs` |
| `src/browser/*.rs` | Direct Rust files, not `src/browser/nested/cookie.rs` |
| `src/account/*/cleanup.rs` | Exactly one directory between `account/` and `cleanup.rs` |
| `src/account/**/cleanup.rs` | Zero or more directories, including `src/account/cleanup.rs` itself |
| `src/rabbitmq/` | The directory and all descendants, not `src/rabbitmq_extra/` |
| `src/**/adapters/` | Every `adapters/` subtree under `src/` |

A single `*` never crosses a separator. A standalone `**` matches zero or more path segments. A trailing `/` makes the match recursive for the entire directory. File patterns permit traversal to matching files without exempting their siblings.

Exceptions relax only the layout check. Continue checking module ownership and content rules inside matching directories. Keep exceptions in project configuration, not source annotations. Reject stale entries that no longer excuse any layout violation.

Report the first invalid path segment once, not every file beneath a misplaced directory. Suggest the canonical destination when known. Do not move files automatically.

```text
error[foli::project_structure]: unexpected file `src/account/email/handler.rs`
  = help: Move the handler to `src/account/email/http/handler.rs`.
  = help: Declare `mod handler;` in `src/account/email/http/mod.rs`.
```

| Path | Expected result |
| --- | --- |
| `src/account/deletion/model/mod.rs` | Pass: domain types |
| `src/account/deletion/http/model.rs` | Pass: HTTP payloads |
| `src/account/deletion/model.rs` | Reject: use `model/mod.rs` |
| `src/account/passkey/workflow/sign_in.rs` | Pass when declared by `workflow.rs` |
| `src/account/passkey/http/handlers.rs` | Reject: use `http/handler.rs` |
| `src/account/passkey/http/helpers.rs` | Reject: no such HTTP role |
| `src/account/email/store/sql/list.sql` | Reject: use `src/account/email/sql/list.sql` |
| `src/account/email/service.rs` | Reject: put use cases in `workflow.rs` or introduce a subfeature |
