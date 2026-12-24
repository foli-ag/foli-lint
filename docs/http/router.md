# Routers

If a handler compiles but you get a 404, follow the route from the feature to the application. Did the feature register the handler? Did its parent merge that router? Did the server mount the branch you’re testing?

## Register an operation

A feature registers its own [handlers](handler.md) in `http/router.rs`. Here’s the [notes API](../anatomy.md):

```rust
// src/notes/http/router.rs
use axum::extract::FromRef;
use utoipa_axum::router::OpenApiRouter;

use super::handler;
use crate::{notes::NotesWorkflow, open_api::route};

pub fn routes<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    NotesWorkflow: FromRef<S>,
{
    route!(Notes, handler::create_note).merge(route!(Notes, handler::list_notes))
}
```

`#[utoipa::path]` describes an operation. It doesn’t register it. The shared `route!` macro in `src/open_api.rs` registers the handler and assigns it to a section of the [OpenAPI document](../open-api.md).

Choose the section by the caller’s task, not the URL or directory. A session feature could register some operations under `Sessions` and others under `Reauthentication`. Calling Axum’s `.route(...)` or `utoipa_axum::routes!` directly in the feature bypasses the shared registration code.

## Merge routes before splitting them

Keep returning `OpenApiRouter<S>` while you combine features. A parent such as `src/account/router.rs` can merge subfeatures without defining any handlers of its own:

```rust
pub(crate) fn email_router() -> OpenApiRouter<EmailState> {
    deletion::http::email_router().merge(email::http::email_router())
}
```

If a parent returns just the Axum router, its routes can work while their documentation disappears. Wait until `src/router.rs` to call `split_for_parts()`. The notes app serves the document it gets from that split:

```rust
// src/router.rs
pub fn app() -> Router {
    let (router, spec) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .merge(notes::routes())
        .split_for_parts();

    router
        .route("/openapi.json", get(Json(spec)))
        .with_state(AppState::default())
}
```

Here `Json` is Axum’s wrapper for the document itself. Feature handlers use the [Utoipa-aware wrapper](handler.md#read-the-body-last).

## Bind shared state at the root

Return a router that still needs its state, such as `OpenApiRouter<EmailState>`. In `src/router.rs`, merge the relevant branches before calling `with_state` for that [application state](../architecture.md#application-state).

A feature can expose separate routers for different states. It can also supply its own provider and install local middleware. Keep application-wide middleware at the root; the linter checks configured state types but doesn’t classify middleware for you.

## Find a missing or duplicate route

`foli::router_coverage` looks for annotated handlers with no registration and for conflicting registrations. Compare the method and the **full path after nesting**:

- `GET /notes` and `POST /notes` are different operations.
- `GET /notes/{id}` and `GET /notes/{note_id}` conflict. Renaming a capture doesn’t change the route.
- Mounting `GET /{id}` under `/notes` can produce the same conflict as registering `GET /notes/{id}` directly.

Finding a registration doesn’t prove your server uses it. The checker can follow some merges and literal prefixes, but not every conditional branch.

## Assembly checks

Test the application router in each configuration you ship. For example, without `EmailState` you might expect session listing to work and email reauthentication to be absent. With both states, test both groups. Compare the mounted routes to the [generated document](../open-api.md#generated-contract-checks) each time.

An optional provider is different from an optional route. A handler that takes `State<Option<Federation>>` can stay mounted and return an error when the provider is unavailable.
