# `http/model.rs` — proposed rules

Use this file for request bodies, path and query parameters, and response shapes specific to the HTTP contract. A database-backed resource shared by SQLx and Utoipa belongs in [`model/mod.rs`](../model.md). A [response wrapper](response.md) owns status, headers and cookies.

Determine input and output roles from registered [handler signatures](handler.md), following aliases, wrappers and nested payloads. For example, `RateLimited<Json<SignIn>, SignInLimit>` exposes `SignIn` as input. A `Serialize` derive alone does not make a type a public response: a handler can serialize a typed request for a protocol library.

## Deny

### `foli::http_model_location`

Define feature-owned HTTP payloads and parameters in `http/model.rs`, not inline in a handler or router. Permit shared inputs from another feature (such as `RedeemEmail`), protocol types supplied by libraries and private serialization types used only inside a response wrapper. Do not infer ownership from a type name or a `ToSchema` derive.

Do not make an HTTP copy of a model just to satisfy this rule. The [shared projection rule](../model.md#folisplit_query_response_model) owns duplicate detection.

### `foli::http_typed_input`

Use a named, typed contract at the HTTP boundary. Reject an unstructured `Json<serde_json::Value>` request, a catch-all query map or a positional tuple for a multi-field path when the operation has a known shape. Accept typed protocol payloads with nested extensible fields. A workflow may receive a protocol conversion after typed extraction.

Use deserializable body types with a schema, and named parameter types with `IntoParams` or an equivalent custom extractor description. Check resolved capabilities, not a required spelling of the derives.

```rust
#[derive(Deserialize, IntoParams)]
pub(super) struct PasskeyPath {
    /// Key belonging to the signed-in account.
    #[param(value_type = String)]
    pub(super) id: PasskeyId,
}
```

A string on the wire does not require a `String` in Rust. Reuse typed IDs and validated values where available.

### `foli::http_typed_output`

Reject an opaque `serde_json::Value` as the resource returned by a JSON operation, including inside `Result`, `Created`, `Accepted`, collections or a custom success wrapper. Point to the response type and suggest the existing shared model when the query already produces the resource. Do not require a separate DTO just to wrap a list.

```rust
// Reject: the client cannot determine the shape of an item.
Result<Json<Vec<serde_json::Value>>, Problem<ReadError>>

// Pass: one type describes both the query result and the response item.
Result<Json<Vec<AccountSummary>>, Problem<ReadError>>
```

Allow a typed response to contain an explicitly described, extensible protocol field, such as a passkey's `public_key`. Do not flag intermediate JSON values that never reach the response.

### `foli::http_write_only_input`

Require `#[schema(write_only)]` or an equivalent schema declaration for input fields identified by an application-configured credential type or an explicit `format = Password`. Do not guess from field names or infer that every secret is input-only. For example, a provisioning URI intentionally issued during setup is an output.

```rust
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct TotpCode {
    /// Six digits, including any leading zero.
    #[schema(pattern = "^[0-9]{6}$", format = Password, write_only)]
    pub code: String,
}
```

Reject a known input-only field on a response path when its serialization is established. `write_only` describes the contract; it does not prevent serialization. If custom serialization makes this uncertain, verify the actual response instead of reporting a proven leak.

### `foli::http_unknown_fields`

Require `#[serde(deny_unknown_fields)]` on application-defined JSON request objects, including empty objects such as `Logout {}` and tagged requests such as `RedeemEmail`. A misspelled `recovery` field on an `UpdateEmail` request must not be silently ignored. Report each type once, even when several handlers reuse it. Exclude response-only types and externally defined types.

When a protocol requires an open object, require an explicit exception on that type. For example, annotate `PasskeyCredential` and `PasskeyAssertion` individually rather than changing the WebAuthn wire contract:

```rust
#[allow(
    foli::http_unknown_fields,
    reason = "Accept additional WebAuthn fields supplied by the browser"
)]
```

Reject file-level, module-level, blank and unused exceptions. Do not automatically add `deny_unknown_fields` to flattened maps or custom deserializers. Check their runtime behavior and document intentionally open inputs with the same type-level exception.

### `foli::http_untagged_outcome`

Reject `#[serde(untagged)]` on application-defined response enums with competing object shapes. Require an explicit discriminator such as `#[serde(tag = "action", rename_all = "snake_case")]` so clients can distinguish variants without guessing from field presence. Do not require tags on simple string enums or rewrite a protocol-defined representation.

For example, `TotpProgress` has two valid states: `{"action":"sign_in"}` and `{"action":"verify_or_cancel","expires_at":"…"}`. Only the second carries a deadline. Verify that generated clients can narrow on `action`. A struct with several optional fields is not by itself evidence of mutually exclusive states.

## Review and acceptance cases

- **Pass:** a partial update uses `Option<bool>` to distinguish omission from explicit `false`. Document how the endpoint handles null.
- **Pass:** a typed WebAuthn input has a reasoned exception on its declaration.
- **Reject:** `UpdateEmail` omits `deny_unknown_fields`, or a module-wide exception covers all passkey inputs.
- **Reject:** `TotpProgress` uses `#[serde(untagged)]` instead of its `action` discriminator.
- **Pass:** password status combines enrollment, freshness and policy. This is not a copy of a query result.
- **Reject:** a handler declares a local request struct or copies every field of a database projection into a response DTO.
- **Reject:** a field with `format = Password` lacks a write-only declaration, or a response serializes a known input-only credential.
- **Contract test:** check that `UpdatePassword.password` is `writeOnly` in OpenAPI and that the actual password status response omits it. Test invalid input separately; a schema pattern is not runtime validation.
