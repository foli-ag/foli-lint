# HTTP models

Use `http/model.rs` for the data specific to an endpoint: request bodies, path and query parameters, and any response shape you need only for HTTP.

For example, a client can send the text of a new note but can’t choose the ID. That makes `CreateNote` a request type. The saved [`Note`](../model.md) already contains everything you want to send back, so there’s no need for a second response struct.

## Define the request

```rust
// src/notes/http/model.rs
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateNote {
    /// Text to save. Include at least one non-whitespace character.
    pub(super) text: String,
}
```

Use a named type when you know the shape of the input. `Json<serde_json::Value>` tells a caller very little about what to send. A typed request can still contain an extensible field when a protocol calls for one.

By default, put `#[serde(deny_unknown_fields)]` on JSON objects your app accepts. That includes empty objects such as `Logout {}` and tagged request enums. If a client sends `{"text":"buy milk","id":42}`, the extra field should cause a rejection instead of quietly disappearing.

This check follows request types through wrappers like `RateLimited<Json<CreateNote>, CreateLimit>`. You don’t need to add the attribute to a type used only in responses.

### Open objects

Some protocols allow senders to add fields you don’t recognize. If that’s intentional, put an exception directly above the request type:

```rust
#[cfg_attr(
    foli_lint,
    allow(
        foli::http_unknown_fields,
        reason = "Accept additional WebAuthn fields supplied by the browser"
    )
)]
#[derive(Deserialize, ToSchema)]
pub(super) struct PasskeyCredential {
    /// Credential identifier supplied by the browser.
    pub id: String,
    // Other fields required by the protocol.
}
```

[Declare the guard for stable Rust](../architecture.md#stable-rust-and-exceptions). Each open type needs its own nonblank reason. File-wide, module-wide, group-wide, and unused exceptions are errors. If you flatten a map or write a custom deserializer, test how it handles an extra field before deciding whether to close the object.

## Name path and query parameters

For ordinary `Path<T>` and `Query<T>` arguments, derive `Deserialize` and `IntoParams` and [reference the type in `params(...)`](../open-api.md#path-and-query-parameters). A custom extractor can describe parameters itself.

```rust
#[derive(Deserialize, IntoParams)]
pub(super) struct PasskeyPath {
    /// Key belonging to the signed-in account.
    #[param(value_type = String)]
    pub(super) id: PasskeyId,
}
```

A string on the wire can still be a typed ID in Rust. Prefer named fields to a positional tuple for several path variables or a catch-all query map. For a partial update, use `Option<bool>` when omission and explicit `false` mean different things. Document how the endpoint treats `null` too.

## Mark input-only credentials

A one-time code is a string because a leading zero matters. Clients should send it but never receive it back.

```rust
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct TotpCode {
    /// Six digits, including any leading zero.
    #[schema(pattern = "^[0-9]{6}$", format = Password, write_only)]
    pub code: String,
}
```

`foli::http_write_only_input` recognizes an explicit `Password` format. It doesn’t guess from field names. A provisioning URI that the server deliberately issues during setup is an output, for instance.

**`write_only` doesn’t stop serialization.** Check that OpenAPI marks the field `writeOnly` and that the actual response omits it. Test invalid codes separately; a schema pattern doesn’t enforce runtime validation.

## Show clients what comes back

Return a named resource even inside a collection or [custom response](response.md). For example, `Json<Vec<Note>>` describes each item; `Json<Vec<serde_json::Value>>` doesn’t. An intermediate JSON value that never reaches the client is a different matter.

If a response has several possible object shapes, give callers a field they can use to tell them apart:

```rust
#[derive(Serialize, ToSchema)]
#[serde(tag = "action", rename_all = "snake_case")]
pub(super) enum TotpProgress {
    /// Setup is complete. Sign in again to continue.
    SignIn,
    /// Confirm the new code or cancel setup before the deadline.
    VerifyOrCancel {
        /// Time after which the pending setup expires.
        expires_at: String,
    },
}
```

A client can now check `action`. Only `"verify_or_cancel"` carries an `expires_at` field. With `#[serde(untagged)]`, the client would have to guess which object it received. Simple string enums don’t need an extra discriminator.
