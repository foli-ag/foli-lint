# `http/router.rs` — proposed rules

A feature router registers operations. A parent router merges subfeatures. The application router supplies shared state and layers, then serves the API and its generated description.

```rust
// session/http/router.rs
pub(crate) fn router() -> OpenApiRouter<AppState> {
    route!(Sessions, handler::current)
        .merge(route!(Sessions, handler::list))
        .merge(route!(Sessions, handler::logout))
        .merge(route!(Sessions, handler::revoke))
}
```

## Deny

### `foli::router_registration`

In the Foli OpenAPI profile, register public feature operations in their owning `http/router.rs` using `route!(Section, handler::operation)` and return an `OpenApiRouter`. Reject direct Axum route registration or direct `utoipa_axum::routes!` calls that bypass section and extractor metadata. Resolve the registration macro rather than matching its spelling.

Allow the shared macro implementation in `open_api.rs`, the application router's final conversion to Axum, and infrastructure routes such as the documentation UI. A registration attaches a typed `Section` for the caller's task, not necessarily the feature's name. For example, the session router registers both `Sessions` and `Reauthentication` operations.

### `foli::router_composition`

Keep the live routes and their OpenAPI descriptions together until application assembly. A parent such as `account/router.rs` merges subfeature routers. Reject extracting the Axum router or discarding the OpenAPI document in a production feature or parent router. Point to the early split and suggest moving it to the application root. Allow test-only calls to `into_openapi()`.

```rust
// account/router.rs — keep the document attached through composition.
pub(crate) fn email_router() -> OpenApiRouter<EmailState> {
    deletion::http::email_router().merge(email::http::email_router())
}
```

The root can call `split_for_parts()` after the configured branches are merged. Serve the resulting document, not a separately maintained list of endpoints.

### `foli::router_coverage`

Pair each annotated [feature handler](handler.md) with its registration by resolved function identity. Report an unregistered operation at its declaration. Reject duplicate registration of the same HTTP method and effective path in a single assembled API; point to both registrations. Different methods on one path are valid.

Combine known nesting prefixes before comparing paths. Compare ordinary path captures by position rather than spelling: `GET /accounts/{id}` and `GET /accounts/{account_id}` conflict. Keep literal segments, single captures and catch-all captures distinct. Do not collapse different paths merely because both can match a particular request.

Account for active configuration and separately built routers. If two routers might be mutually exclusive and composition cannot be established statically, check the actual builds instead of reporting a collision. Do not flag unannotated helpers or infer ownership from a URL prefix.

### `foli::router_state_binding`

Bind shared application state and install application-wide middleware at the application root. Reject binding a configured aggregate state such as `AppState` or `EmailState` in a feature or parent router. Return `OpenApiRouter<S>` awaiting that state instead. Apply the same rule to middleware explicitly designated as root-owned, not to every `.layer(...)` call.

Resolve state and layer types, including aliases. Do not infer ownership from a method name. Dedicated provider state and feature-local layers are valid.

```text
error[foli::router_state_binding]: feature router binds shared EmailState
  = help: Return OpenApiRouter<EmailState> from the feature.
  = help: Merge it with the other email routes before calling with_state in src/router.rs.
```

## Review and acceptance cases

- **Pass:** a feature with mixed dependencies exposes `router()` for `AppState` and `email_router()` for `EmailState`. An email-only feature can expose just `router() -> OpenApiRouter<EmailState>`.
- **Pass:** OIDC binds its provider locally; the root attaches shared session layers only to applicable routers.
- **Pass:** a deletion operation under `/auth/email/...` remains in the deletion feature. Choose its [section](../open-api.md) by the caller's task.
- **Reject:** a public endpoint is mounted with a raw `.route(...)` and never receives the shared registration metadata.
- **Reject:** a parent merges child routers but returns only the Axum half of `split_for_parts()`.
- **Reject:** a direct registration and a nested registration produce the same method and effective path in the same build.

## Assembly checks

Exercise the application router, not just isolated feature routers. For example, with `AppState` and no `EmailState`, session listing remains available while email reauthentication is absent. With both states, both groups should be present. Compare mounted operations with the [generated document](../open-api.md) for each build. Only expect a route to disappear when its router is conditionally mounted: a handler using `State<Option<Federation>>` may intentionally remain mounted when its provider is unavailable.
