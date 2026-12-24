# OpenAPI

When a 403 is missing from the generated documentation, start with the code that can return it. If an extractor rejects the request before the handler runs, fix the extractor’s description. Adding a 403 to the handler would leave every other endpoint using that extractor with the same bug.

These conventions apply to apps that use Utoipa with the shared `route!` macro in `src/open_api.rs`.

## Write for the caller

Give each registered handler a short summary, a blank line, and a description. Use the description to answer a question a caller is likely to have:

```rust
/// Revoke another session
///
/// Use an ID from the active session list. A 404 can also mean you supplied
/// the current session’s ID. To end that session, sign out instead.
#[utoipa::path(delete, path = "/auth/sessions/{id}", params(Target))]
```

The summary says what the operation does. The description explains a surprising result and what to do next. `foli::openapi_operation_docs` checks that both parts exist. It can’t tell whether the prose helps.

## Where to fix missing information

Keep the method, path, and necessary parameter mappings in `#[utoipa::path]`. Don’t repeat request bodies, responses, security requirements, tags, examples, or prose there.

| What’s missing or wrong? | Where to look |
| --- | --- |
| Request body | [Handler argument](http/handler.md#read-the-body-last) or its wrapper |
| Path or query parameter | [Parameter type or custom extractor](#path-and-query-parameters) |
| Required cookie, sign-in, or extractor failure | [Extractor description](http/extractor.md#describe-the-argument-the-handler-receives) |
| Success status, body, or headers | [Response type](http/response.md) |
| Error status or public problem | [HTTP problem](error.md#choose-a-public-response-for-each-failure) |
| Navigation section | [`route!` registration](http/router.md#register-an-operation) |
| Field name, format, or constraint | [HTTP model](http/model.md) or [domain model](model.md) |

## Path and query parameters

Describe each parameter once. For ordinary `Path<CallbackPath>` and `Query<Callback>` arguments, write `params(CallbackPath, Callback)`. Reference the types rather than listing their fields again.

If a custom `EmailQuery` extractor already contributes parameters through `Extractor::describe`, leave `params(EmailQuery)` out. Otherwise a single query field can appear twice. Check the final names after renaming fields or nesting routes. A JSON property with the same name as a query parameter doesn’t describe that parameter.

## Document fields and variants

`foli::openapi_field_docs` warns at the declaration and names a handler that exposes it. Add a `///` comment to the field or variant itself. A private Rust field can still appear in a public response.

For example, “Expiration time” adds little to `expires_at`. Say what expires and what the caller should do about it:

```rust
/// Confirm the new code before this time or start setup again.
pub expires_at: Timestamp,
```

For an [enum with several outcomes](http/model.md#show-clients-what-comes-back), explain when each variant occurs as well as what its fields mean. Callers need both pieces of information.

The warning follows known wrappers, collections, flattened fields, and response delegates. Document the properties the client sees, including optional and write-only fields. A flattened wrapper doesn’t introduce a new property of its own. If you describe a custom type as a string, document the string rather than its internal fields.

## Don’t patch individual operations

It’s fine for shared registration code to set document metadata or assign sections. Don’t look up one generated operation by path or ID to replace its security rules, responses, or description. Fix the source in the table above, regenerate the document, and check every endpoint that shares that source.

## Generated contract checks

The linter reads Rust source and compiler output. It doesn’t open the finished document. Test that document alongside real requests for [each router configuration](http/router.md#assembly-checks).

1. **Find the operation.** Check that its ID is unique, its section is correct, and its summary and description are present.
2. **Build a request.** Each path variable needs exactly one required path parameter. Check for duplicate query parameters, broken schema references, and wrappers that hide the real body.
3. **Try the authentication combinations.** Does the endpoint require both cookies or either one? Can an extractor return 401 even when the handler returns plain `Json<T>`?
4. **Compare the responses.** Check success and failure statuses, media types, and bodies. If an enum has multiple outcomes, can the generated client tell them apart?

The [notes API tests](https://github.com/foli-ag/foli-lint/blob/main/examples/notes-api/tests/http.rs) give a small example: they compare the schema of a created note with a list item, check that the request rejects unknown fields, and look for the 422 problem response.
