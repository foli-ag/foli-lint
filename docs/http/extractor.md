# `http/extractor.rs` — proposed rules

An extractor turns request parts into typed inputs or proofs. A policy decides whether to admit the request. The workflow still checks live authorization when it performs the operation.

## Deny

### `foli::extractor_location`

Keep feature-specific implementations of Axum request extraction, admission policies and their OpenAPI descriptions in `http/extractor.rs`. The extracted type can live elsewhere: `EmailQuery` belongs in [HTTP models](model.md), while `Authenticated<Personal>` is a proof owned by the session feature. Do not move proof constructors into HTTP.

Allow shared adapters outside features, such as `browser/extractor.rs`, generic descriptions in `open_api.rs` and library implementations. Scope the rule to handwritten implementations, not derives.

### `foli::extractor_contract`

Each argument of a registered operation must resolve to an implementation of the application's `open_api::Extractor` for its **actual signature type**. A wrapper may satisfy this through a generic implementation. Do not require every nested policy or payload to implement the trait independently. Never infer security from a route prefix.

For example, the recent-session extractor reuses the ordinary session requirement and adds its own typed rejection:

```rust
impl Extractor for Recent<Authenticated<Personal>> {
    fn describe(operation: &mut Operation, components: &mut Components) {
        Authenticated::<Personal>::describe(operation, components);
        Self::describe_rejection::<Problem<RecentAuthenticationError>>(operation);
    }
}
```

An explicit empty implementation is valid for inputs with no additional effects, such as `State<T>`. Reuse compiler diagnostics when the registration macro already rejects a missing implementation. Do not require a second declaration of a rejection already supplied by delegation or the handler's result.

### `foli::extractor_state`

Keep feature extractors generic over the router state. Reject implementations tied to an aggregate such as `FromRequestParts<AppState>` or `FromRequestParts<EmailState>`, including through aliases. Request only the dependencies used by the extractor through `FromRef<S>`. Extractors that need no state do not need a `FromRef` bound.

```rust
impl<S: Send + Sync> FromRequestParts<S> for Authenticated<Personal>
where
    Sessions: FromRef<S>,
{
    type Rejection = Problem<AuthenticationError>;
    // Extract the cookie and call Sessions::from_ref(state).authenticate(...).
}
```

### `foli::extractor_rejection`

Require a typed `Rejection` for fallible feature extractors. Use `Problem<E>` from the [HTTP error contract](../error.md) or an equivalent typed rejection with a documented response. Reject bare `StatusCode`, strings and raw `Response`, including through aliases. Allow `Infallible` for extraction that cannot fail.

Check the extractor's `Rejection`, not an admission policy's `Denial`. Shared infrastructure such as `browser/extractor.rs` is outside this rule. A feature extractor that delegates to infrastructure must still translate failures into its own typed contract.

### `foli::manual_admission`

Reject handlers that invoke a request admission policy directly. Use a composed argument such as `RateLimited<Json<SignIn>, SignInLimit>` instead. Identify the policy by its resolved API, not a method name or status code. Allow matching workflow outcomes such as `Start::Throttled`; do not require every denial to use 429.

## Source lint cases

- **Pass:** a generic extractor requests `Sessions: FromRef<S>` and returns `Problem<AuthenticationError>` on failure.
- **Pass:** optional `CancellationCookies` uses `Infallible` when missing credentials simply mean no proof.
- **Reject:** an extractor is implemented only for `AppState`, even if it reads just one field.
- **Reject:** a feature extractor propagates a raw `StatusCode` from a lower-level extractor.
- **Reject:** a handler invokes `Policy::admit` itself, even if it propagates the denial with `?`.

## Contract tests and acceptance cases

Check the [generated operation](../open-api.md) and runtime behavior together. A trait implementation alone cannot prove these properties:

- **Wrapped body:** `RateLimited<Json<EmailRequest>, EmailRequestLimit>` exposes `EmailRequest`, not the policy. A throttled email request preserves the normal 202 response; password throttling can return 429.
- **Required vs optional:** `CancellationCookies` requires both cookies together. `Option<CancellationCookies>` also allows no cookies. Do not turn the pair into alternatives.
- **Handled rejection:** `Result<Cookie<Mfa>, CookieError>` lets the handler map a missing cookie to an invalid code. It does not imply optional authentication.
- **Custom query:** `EmailQuery` contributes query parameters and its filter rejection once, without a duplicate handler declaration.
- **Reject:** an extractor queries the session store directly. Call the session workflow instead; see [HTTP persistence](handler.md#folihttp_persistence).
