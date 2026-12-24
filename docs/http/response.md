# Responses

Most endpoints don’t need a `http/response.rs` file. If all you need is a status and a body, return one of these types from `sebs_utoipa_axum::response`:

| What the client receives | Handler success type |
| --- | --- |
| 200 and a JSON body | `Json<T>` |
| 201 and the resource you just created | `Created<Json<T>>` |
| 202 with a body | `Accepted<Json<T>>` |
| 202 without a body | `Accepted<()>` |
| 204 without a body | `NoContent` |

Use [HTTP models](model.md) for the contents of the body and [HTTP problems](../error.md) for errors.

## When a status and body aren’t enough

Signing out might clear a session cookie and return 204. Rather than building a tuple in the handler, give that outcome a name:

```rust
// src/session/http/response.rs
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

The handler can now return `Ok(LoggedOut)`. Any other handler that signs the caller out can return the same type.

The two traits differ by one letter:

- Axum calls **`IntoResponse`** to send the response to the client.
- Utoipa uses **`IntoResponses`** to describe the possible responses in OpenAPI.

Implement or derive both for a custom success type. The `Note` inside `Json<Note>` doesn’t need either trait. Put the implementations beside the wrapper in `http/response.rs`, including the code that sets headers or builds redirects.

## Choose a status that fits the body

Use the standard response types inside your wrapper too. For a pending challenge, return `(Cookie::<Mfa>::set(token), Accepted(()))` instead of setting `StatusCode::ACCEPTED` by hand.

Don’t pair a 204 with `Json(value)`. If the client needs the value, choose a status that permits a body. Otherwise use `NoContent`. A redirect such as `Redirect::to(...)` or a custom media type can use its own representation.

## Set and clear cookies

If you use `foli_axum_cookie`, call `Cookie::<K>::set(token)` or `Cookie::<K>::clear()`. The adapter handles encoding, security attributes, and appending multiple cookies. A direct `headers.insert(SET_COOKIE, value)` can replace a cookie you just set.

Keep cookie credentials out of JSON bodies and examples. Test issuance and clearing, including the case where a response sets more than one cookie.

## Document every success status

Suppose a sign-in either issues a session (204) or starts an MFA challenge (202). A client needs to know about both branches:

```rust
impl IntoResponses for PasswordGrant {
    fn responses() -> BTreeMap<String, RefOr<ApiResponse>> {
        let mut responses = SessionIssued::responses();
        responses.extend(Accepted::<()>::responses());
        responses
    }
}
```

If two branches both return 204 with the same description, one entry is enough. `foli::response_status_mismatch` compares the statuses it can identify, not the number of variants.

## Reuse an existing description

`LoggedOut` delegates to `NoContent::responses()` because that already supplies its status and body description. There’s no need to rebuild the same map by hand.

If the public contract also promises a particular header, media type, schema, or redirect destination, include that information. Two responses with the same status aren’t necessarily interchangeable.

## Test each branch

Compare the status, media type, and body of each response with the [generated operation](../open-api.md#generated-contract-checks). Check that 204 responses are empty. For a redirect, verify the actual `Location` and any required `Referrer-Policy` on every branch. A successful trait check can’t tell you where a browser will end up.
