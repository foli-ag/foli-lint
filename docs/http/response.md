# `http/response.rs` — proposed rules

Use a standard typed response whenever it describes the entire success contract. Introduce a custom response only for transport behavior such as cookies, headers, redirects or distinct success statuses. Keep errors in [`http/error.rs`](../error.md).

| Success | Standard type from `sebs_utoipa_axum::response` |
| --- | --- |
| 200 JSON | `Json<T>` |
| 201 with a resource | `Created<Json<T>>` |
| 202 with or without a payload | `Accepted<Json<T>>` or `Accepted<()>` |
| 204 without a body | `NoContent` |

## Deny

### `foli::response_location`

Define custom feature success wrappers and their response implementations in `http/response.rs`. Keep cookie issuance, clearing, redirect construction and response header mutation out of handlers. Return a named wrapper instead. Reuse shared wrappers across features; do not require a local file just to re-export one.

This rule applies to feature endpoint responses, not every use of `IntoResponse`. Allow middleware, infrastructure implementing `IntoResponseParts`, policy denials and shared problem adapters.

### `foli::response_contract`

For each locally defined custom success type returned by a registered endpoint, require both Axum `IntoResponse` and Utoipa `IntoResponses`. Resolve the actual success type through `Result` and aliases. Count derived implementations. Do not require either trait on inner payloads carried by `Json<T>`. Use existing compiler errors when they already diagnose a missing trait.

```rust
// session/http/response.rs
pub(crate) struct LoggedOut;

impl IntoResponse for LoggedOut {
    fn into_response(self) -> Response {
        (Cookie::<Session>::clear(), NoContent).into_response()
    }
}

impl IntoResponses for LoggedOut {
    fn responses() -> BTreeMap<String, RefOr<ApiResponse>> {
        NoContent::responses()
    }
}
```

### `foli::response_typed_status`

Use the standard success type from the table above inside `IntoResponse` when it expresses the intended status and body. Reject a raw status tuple or status override that duplicates it. For example, use `(Cookie::<Mfa>::set(token), Accepted(()))` instead of `(Cookie::<Mfa>::set(token), StatusCode::ACCEPTED)`. Reject a 204 paired with a known body; suggest `NoContent` or a body-bearing status, not silently dropping the payload.

Allow `Redirect::to(...)`, custom media types and statuses without an equivalent standard wrapper. Checking `response.status()` in middleware to add `WWW-Authenticate` is not constructing a success response.

### `foli::response_typed_cookie`

In applications using `foli_axum_cookie`, reject direct writes to `Set-Cookie` in feature HTTP code, including header tuples, builders and `HeaderMap` mutations. Resolve header constants, aliases and case-insensitive literals. Use `Cookie::<K>::set(token)`, `Cookie::<K>::clear()` or a shared response part such as `StartBrowser`. The cookie adapter owns encoding, security attributes and appending multiple cookies without replacing earlier ones.

Do not flag the cookie adapter itself, inspection of response headers in tests or unrelated headers such as `Referrer-Policy`. A typed cookie still belongs in a response wrapper, not in the handler.

### `foli::response_status_mismatch`

Compare the success statuses produced by `IntoResponse` with those declared by `IntoResponses` when both can be resolved. Follow known wrappers and delegated `responses()` calls. Compare distinct statuses, not the number of enum variants. Report a missing status at the runtime branch and point to the incomplete declaration. Do not infer a mismatch from an unresolved helper, a dynamic response map or a possible framework failure.

For example, `PasswordGrant` issues a session (204) or starts an MFA challenge (202). Its contract needs both:

```rust
impl IntoResponses for PasswordGrant {
    fn responses() -> BTreeMap<String, RefOr<ApiResponse>> {
        let mut responses = SessionIssued::responses();
        responses.extend(Accepted::<()>::responses());
        responses
    }
}
```

In contrast, `Updated` may clear a cookie on reset but not on enrollment. Both branches return 204 with no body, so one `NoContent::responses()` is sufficient.

### `foli::response_redeclared_contract`

Reject a manually rebuilt OpenAPI entry when an existing response type's `responses()` supplies the complete contract. For example, `EmailAccepted` adds browser state and delegates to `Accepted::<()>::responses()`. Name the equivalent delegate in the diagnostic.

A matching status alone does not establish equivalence. Allow manual declarations when delegation would lose documented headers, media types, schema, descriptions or other metadata. If equivalence cannot be established, do not emit a deny diagnostic.

## Contract tests and acceptance cases

- **Pass:** `LoggedOut` clears the session cookie and advertises 204. A 204 response has no body.
- **Pass:** `PasswordGrant` documents both the 204 session branch and the 202 MFA branch. Two branches with the same status and body may share one entry.
- **Reject:** a handler returns `(Cookie::<Session>::set(token), NoContent)` directly. Suggest `SessionIssued(token)`.
- **Reject:** `(StatusCode::NO_CONTENT, Json(value))` pairs a body with 204 (`response_typed_status`).
- **Reject:** `headers.insert(SET_COOKIE, value)` bypasses the cookie adapter (`response_typed_cookie`).
- **Reject:** `PasswordGrant` advertises only 204 despite its known 202 branch (`response_status_mismatch`).
- **Reject:** `LoggedOut` manually recreates the exact `NoContent::responses()` entry (`response_redeclared_contract`).
- **Pass:** federation's `Completed` declares a 303 response with a custom description of the redirect destinations.
- **Contract test:** exercise each branch and compare status, media type and payload with the generated operation. Check that the federation callback sends the intended `Location` and `Referrer-Policy: no-referrer` on every 303 branch.
- **Cookie test:** verify issuance, clearing and preservation of multiple `Set-Cookie` headers. A reused browser binding need not issue another cookie. Never include a cookie credential in the JSON body or an example.
