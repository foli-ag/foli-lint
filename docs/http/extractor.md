# Extractors

An extractor runs before the handler. It can turn a cookie into a verified session, parse query parameters, or stop a request that’s over its rate limit. That means even a handler returning plain `Json<T>` can have a 401 response.

## Where to put the code

Put feature-specific Axum extraction, admission policies, and their OpenAPI descriptions in `http/extractor.rs`. The value you extract can live elsewhere. A query type belongs in [`http/model.rs`](model.md), while a proof that a session is valid belongs to the feature that verifies sessions.

Keep shared adapters, such as browser cookie handling, in their shared module. You don’t need to copy them into each feature.

## Ask for one dependency

Suppose an extractor reads a session cookie. It needs the session workflow, not every dependency on the router. These are the relevant parts of its implementation:

```rust
impl<S: Send + Sync> FromRequestParts<S> for Authenticated<Personal>
where
    Sessions: FromRef<S>,
{
    type Rejection = Problem<AuthenticationError>;

    // In from_request_parts, read the cookie and call
    // Sessions::from_ref(state).authenticate(...).
}
```

Keeping `S` generic lets the extractor work with any router that can provide `Sessions`. An implementation for `FromRequestParts<AppState>` would tie it to one [application state](../architecture.md#application-state). If the extractor uses no state, leave out the `FromRef` bound.

Call the workflow rather than querying the session store directly. The workflow that performs a sensitive action still has to check whether the caller is authorized at that point.

## Explain a rejection

Give fallible extractors a named `Rejection`, such as [`Problem<AuthenticationError>`](../error.md), so callers know what a failure means. Translate lower-level failures rather than passing through a bare `StatusCode`, string, or raw `Response`. If extraction can’t fail, use `Infallible`.

`foli::extractor_rejection` checks the extractor’s `Rejection`. A rate-limit policy’s `Denial` is a separate type.

## Describe the argument the handler receives

If your app defines `open_api::Extractor`, each registered handler argument needs an implementation for the type in its signature. A generic implementation for a wrapper can cover many different payloads. You don’t need an implementation for each type nested inside it.

For example, an operation that needs a **recent** sign-in can reuse the ordinary session description and add one possible failure:

```rust
impl Extractor for Recent<Authenticated<Personal>> {
    fn describe(operation: &mut Operation, components: &mut Components) {
        Authenticated::<Personal>::describe(operation, components);
        Self::describe_rejection::<Problem<RecentAuthenticationError>>(operation);
    }
}
```

Don’t repeat those requirements on the handler. A `State<T>` argument contributes nothing to the public API, so its description can be empty.

## Apply a rate limit before the handler

Use a composed argument such as `RateLimited<Json<SignIn>, SignInLimit>` instead of calling `Policy::admit` in the handler. Keep this argument last because it reads the body.

A workflow can still return a business outcome like `Start::Throttled`. Choose the public response deliberately: an email request might always return 202 to avoid revealing whether an account exists, while a password attempt might return 429.

## Test what clients see

Check both actual requests and the [generated operation](../open-api.md#generated-contract-checks). A trait implementation can compile while describing the wrong behavior.

- For a wrapped body, does the document show `SignIn` rather than the rate-limit policy?
- If two cookies are required together, does the document require **both**? For an optional pair, test neither cookie, both cookies, and each cookie alone.
- If the handler accepts `Result<Cookie<Mfa>, CookieError>` to map a missing cookie to an invalid code, does the documentation preserve that distinction? Handling a rejection doesn’t make authentication optional.
- If a custom extractor describes query parameters and a rejection, does each appear only once?
