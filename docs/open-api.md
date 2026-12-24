# OpenAPI — proposed rules

Write each fact once. The operation's doc comment describes behavior; the Rust signature supplies the contract; the [router](http/router.md) selects the navigation section. The shared `open_api.rs` adapter combines them. These checks target projects using the Foli Utoipa integration.

```rust
/// Revoke another session
///
/// Use a session ID from the active session list. A **404** also covers the
/// current session; use sign-out to end that session.
#[utoipa::path(delete, path = "/auth/sessions/{id}", params(Target))]
```

## Deny

### `foli::openapi_inferred_contract`

Keep HTTP method, path and necessary wire mappings, including typed `params(Target)` or `params(CallbackPath, Callback)`. Reject manually supplied request bodies, response lists, security, tags, examples, summaries or descriptions in `#[utoipa::path]`. Inspect the attribute itself, not the generated code. Do not forbid schema or parameter annotations on types.

| Missing information | Fix the owner |
| --- | --- |
| JSON request body | [Handler signature](http/handler.md) or wrapper integration |
| Parameters, cookies or typed rejection | [Extractor description](http/extractor.md) |
| Success status or representation | [Response type](http/response.md) |
| Error status or problem variant | [HTTP problem](error.md) |
| Navigation label | Typed `Section` selected at registration |
| Property name, format or constraints | [HTTP model](http/model.md) or [shared model](model.md) |

### `foli::openapi_parameter_source`

Give each path or query parameter one owner. For ordinary `Path<T>` and `Query<Q>` arguments, reference their parameter types in `params(...)`. Reject a repeated type, an unrelated parameter type or a handwritten field list duplicating a typed declaration. Resolve aliases; compare types, not local binding names. Do not infer query parameters from the JSON body.

- **Pass:** the federation callback takes `Path<CallbackPath>` and `Query<Callback>` and declares `params(CallbackPath, Callback)`.
- **Pass:** `EmailQuery` supplies parameters through `Extractor::describe`, so the handler omits `params(EmailQuery)`.
- **Reject:** the same handler also declares `params(EmailQuery)` when the extractor already contributes those parameters.

Only diagnose duplicate or missing ownership when the source establishes it. Check the generated parameter list for custom extractors and nested routes. Use the final wire names, including renames, and compare by location and name.

### `foli::openapi_operation_docs`

Require a nonempty first paragraph, a blank line and a nonempty description on every registered operation. Read effective Rust doc attributes, including `///`. Do not require endpoint documentation on private helpers. Suggest a short verb and object without a final period, then explain the consequence most relevant to the caller. Judge prose quality in review, not with a verb allowlist.

### `foli::openapi_operation_patch`

Reject production code that targets an individual generated operation by path or operation ID to replace its request body, responses, security, tags or documentation after registration. Point to the override and suggest the owner in the table above. For example, fix a missing 403 on a recent-session endpoint in the extractor or problem contract, not by inserting it into a generated path.

Allow shared document metadata, `Section::describe`, extractor descriptions and the registration adapter's normal use of `get_openapi_mut()`. Reading the generated document in a test is not a patch. Do not ban all mutable OpenAPI access.

## Warn

### `foli::openapi_field_docs`

Flag missing descriptions on client-visible fields and variants declared by the application, including those nested inside wrappers. Follow schema reachability rather than Rust `pub` visibility. Report a shared field once at its declaration, not once per consuming operation. Exclude hidden fields, purely internal types, generated code and external protocol schemas.

The warning names the Rust declaration and one registered handler that exposes it. Add `///` there, not on the handler or a wrapper. For example, `TotpSetup::expires_at` should explain what expires and what the caller must do next. A private field such as `VerifiedAddress::verified_at` still appears in the response. For `TotpProgress::VerifyOrCancel { expires_at }`, document both when the variant applies and what its deadline controls. These are separate facts even if the declarations share a line.

- Follow known JSON and parameter wrappers, direct `IntoResponses` delegates and recognized extractor descriptions. Check nested payloads, including array elements and different instantiations of a generic page. A `ToSchema` derive alone is not evidence of exposure.
- Skip members omitted by Utoipa's Serde skip flags or the applicable `#[schema(ignore)]` or `#[param(ignore)]`. Neither `ignore = false` nor `skip_serializing_if` hides a member unconditionally. `write_only` inputs still need documentation.
- Follow `#[serde(flatten)]` and positional fields to their children without requiring prose for a nonexistent property. A scalar `value_type = String` still needs a field description but does not expose the original type's fields.

This is a source warning, not proof about the rendered document. Check custom serializers, schema overrides, recursive generic wrappers and generated variant descriptions against the built contract.

## Generated contract checks

These require the built document or runtime examples. Keep them separate from source lints.

- For each [assembled router configuration](http/router.md#assembly-checks), verify nonempty, unique operation IDs and exactly one declared navigation section per operation. Check the rendered summary and description are nonempty.
- Check every path variable has exactly one required path parameter, with no extras. Look for duplicate query parameters and unresolved nested local schema references. Check that tagged response variants remain distinct.
- Compare request bodies, status codes, media types and typed problem responses to representative requests. Include a wrapped JSON input and an endpoint whose only failure comes from extraction.
- Check security alternatives explicitly. For example, the federation callback requires a browser cookie with or without a session; identity confirmation requires both. Do not infer either requirement from the URL.
- Check that a session-only argument can contribute 401 even when its handler returns plain `Json<T>`. Confirm that public email entry does not acquire a session requirement through a shared wrapper.

## Review before shipping an API change

Inspect the rendered Scalar operation and a generated TypeScript caller. Verify that callers can distinguish success variants, recover from actionable errors and resume multi-step operations after a reload. Preserve intentional ambiguity about account existence. Do not patch generated JSON or TypeScript to hide a source defect.
