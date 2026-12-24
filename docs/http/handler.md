# `http/handler.rs` — proposed rules

A handler extracts typed inputs, delegates the use case and translates its outcome into an HTTP response. The workflow owns authorization and transaction boundaries.

```rust
/// Enable authenticator codes
///
/// Confirm setup in the original session. Success signs out every device.
#[utoipa::path(post, path = "/account/totp")]
pub(super) async fn enable_totp(
    owner: Recent<Authenticated<Personal>>,
    State(totp): State<Totp>,
    Json(input): Json<TotpCode>,
) -> Result<LoggedOut, Problem<TotpError>> {
    totp.change(&owner, Change::Enable, &input.code).await?;
    Ok(LoggedOut)
}
```

## Deny

### `foli::handler_location`

Define registered feature operations in the owning feature's `http/handler.rs`. Identify operations by registration and resolved `utoipa::path` attributes, not by whether a function is async. Private helpers such as federation's shared `begin` are not endpoints. Do not require them to have route annotations.

### `foli::http_persistence`

Reject SQL execution, acquiring a connection, transaction control, database handle parameters and direct store access throughout feature HTTP code, including helpers and extractors. Resolve the API rather than matching words such as `begin`. Suggest a workflow method, not a local wrapper around the database call. A workflow containing a private pool is a valid dependency.

### `foli::handler_state`

Extract the specific dependencies needed by the operation, not the application's aggregate state. For example, replace `State<AppState>` with `State<Sessions>` and register the projection via `FromRef`. Allow multiple typed dependencies, `State<Option<Federation>>` and dedicated provider state. Identify aggregate types from application configuration rather than a name ending in `State`.

### `foli::handler_workflow_construction`

Reject workflow construction in handlers and their HTTP helpers, including struct literals, constructors and builders. Identify the [workflow type](../workflow.md) through resolved definitions and aliases, not method names such as `new`. Construct workflows in `state.rs` and expose them through `FromRef`. Handlers extract `State<Workflow>` and may pass the injected workflow to helpers.

```text
error[foli::handler_workflow_construction]: handler constructs `Sessions` directly
  = help: Move construction to `state.rs` and expose `Sessions` through `FromRef`.
  = help: Replace `Sessions::new(pool, settings)` with a `State(sessions): State<Sessions>` argument.
```

### `foli::handler_json`

For JSON operations use `sebs_utoipa_axum::response::Json` for both input and output, keeping the name `Json` visible to Utoipa. Accept a qualified path ending in `Json`. Reject Axum's own JSON wrapper or a renamed import at the signature. A body-consuming extractor must come last, including when nested in `RateLimited<Json<T>, P>`. Do not mistake a JSON **return** type for an input.

### `foli::handler_result`

Return a concrete [success type](response.md), or `Result<Success, Problem<E>>` for fallible operations in the Foli problem profile. Reject opaque `impl IntoResponse`, raw `Response`, ad hoc status tuples and `anyhow::Result` at the endpoint boundary. Resolve aliases. An extractor may reject a request even when the handler itself is infallible. Use `?` for domain errors; see [error mappings](../error.md).

## Review and acceptance cases

- **Pass:** `current(actor: Authenticated<Principal>) -> Json<Personal>` returns verified state without an extra workflow call. Do not count calls, branches or lines.
- **Pass:** check an explicit confirmation field, parse a typed input, or map a committed `Ok(Completion::Rejected)` to a problem.
- **Pass:** extract `State<Option<Federation>>` and pass the injected value to a shared helper.
- **Reject:** a handler or its helper creates `Sessions { ... }` instead of receiving the injected workflow.
- **Reject:** a handler's private helper calls `tx.account().deletion()`. Moving the call out of the endpoint does not fix the dependency.
- **Review:** deciding which actions remain available from attempt counts or account state belongs in domain logic. Rendering actions already decided by the workflow belongs in HTTP.
