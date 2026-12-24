# `error.rs` and `http/error.rs` — proposed rules

A domain error tells the caller what failed. An HTTP problem tells the client what it may know and how to respond. Keep these types separate even when their variants look similar.

| File | Owns |
| --- | --- |
| `error.rs` | Typed domain failures and conversions into them |
| `http/error.rs` | `sebs_problem::Problem` enums, statuses and conversions from domain failures |
| `http/handler.rs` | Propagation with `?` and selection of responses for successful workflow outcomes |

Create only the files a feature needs. Allow multiple error types per file and reuse another feature's errors. Scope the rules to application features, not library contracts, CLI commands or generated code.

## Example: one failure, two HTTP contracts

```rust
// session/error.rs
#[derive(Debug, thiserror::Error)]
pub(super) enum RevocationError {
    #[error("session is no longer active")]
    Unauthenticated,
    #[error("session not found")]
    NotFound,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}
```

```rust
// session/http/error.rs
use super::super::error::RevocationError;
use sebs_problem::Problem;

#[derive(sebs_problem::Problem)]
pub(super) enum RevokeError {
    #[response(status = 401)]
    AuthenticationRequired,
    #[response(status = 404)]
    SessionNotFound,
    #[response(status = 503)]
    #[problem(internal)]
    Unavailable,
}

impl From<RevocationError> for Problem<RevokeError> {
    fn from(error: RevocationError) -> Self {
        match error {
            RevocationError::Unauthenticated => RevokeError::AuthenticationRequired.into(),
            RevocationError::NotFound => RevokeError::SessionNotFound.into(),
            RevocationError::Internal(cause) => cause.into(),
        }
    }
}
```

For authentication, the same `NotFound` maps to **401**, not **404**. In the conversion to `Problem<AuthenticationError>`, explicitly group `Unauthenticated | NotFound`. The domain should not decide which distinction to disclose.

## Rules — deny by default

### `foli::domain_error_location`

Define feature error types and handwritten conversions into them in the owning feature's `error.rs`. Keep HTTP statuses, `Problem` and response implementations out of domain code. Identify error types by resolved `thiserror::Error` derives or `std::error::Error` implementations, not by an `Error` suffix. Both a unit struct like `InvalidAddress` and an enum like `Rejection` count. An ordinary outcome enum in `model/mod.rs` does not become an error just because it has a `Rejected` variant.

### `foli::http_error_location`

Define HTTP problem enums and their `From<DomainError> for Problem<HttpError>` implementations in the **destination** feature's `http/error.rs`. A handler may construct a problem for a missing input or a typed workflow outcome. It must not define a new problem type or conversion implementation. Resolve imports and aliases; do not flag use sites or re-exports.

### `foli::problem_internal_variant`

When a problem contract accepts `anyhow::Error`, require exactly one `#[problem(internal)]` unit variant with a 5xx status. Do not prescribe its name or hardcode 503. A validation-only contract such as `account/email`'s `FilterError` needs no internal variant. Do not infer the requirement from a crate-wide dependency on `anyhow`.

### `foli::problem_cause`

When mapping an internal `anyhow::Error`, preserve the cause through `cause.into()` or `Problem::from(cause)`. Allow additional safe context and explicit redaction. Reject discarding a known cause to construct a bare internal variant, or inserting its display/debug text into a public problem title, detail or instance. Point to the conversion and the offending expression. Constructing an unavailable response when there is no underlying error is not a discarded cause.

### `foli::inline_problem_mapping`

Reject handlers that match a workflow's `Err` variants solely to translate them into HTTP problems. Move the conversion to `http/error.rs` and use `?` at the call site. Do not flag `.map_err(Problem::from)`, request parsing, or matching an `Ok` outcome after a transaction has committed.

For example, the passkey list and federation identities handlers both map `RecentError` to `Problem<AuthenticationError>`. A shared conversion in `session/http/error.rs` could replace both matches. Federation start uses a different problem type and needs its own mapping.

### `foli::problem_catch_all`

Reject catch-all arms (`_` or a binding that matches every remaining variant) when mapping a local, exhaustive domain error enum to a public problem. List intentionally equivalent variants with `|` so a new failure requires an explicit disclosure decision. Allow necessary fallbacks for non-exhaustive external errors. This is not a ban on wildcard matches in driver constraint handling or successful workflow outcomes.

## Review guidance

- Use typed failures for decisions callers must make. Distinguish stale writes from missing rows before adding `anyhow` context. Keep unexpected failures diagnostic; avoid converting them to strings.
- When a denial consumes an attempt, commit the recorded rejection before returning the client error. Propagate commit failures. A blanket ban on `Err` after a commit would reject legitimate workflows.
- Check that driver diagnostics are safe before logging. Test that a synthetic private failure produces one correlated event and no private text in JSON or OpenAPI.

## Acceptance cases

| Example | Expected result |
| --- | --- |
| `InvalidAddress` derives `thiserror::Error` in `model/mod.rs` | `domain_error_location` |
| `Problem` enum declared in a handler | `http_error_location` |
| Validation-only `FilterError` with just a 400 response | Pass |
| An `anyhow` conversion targets a contract with no internal variant | `problem_internal_variant` |
| `Internal(cause) => cause.into()` | Pass |
| `Internal(_) => RevokeError::Unavailable.into()` | `problem_cause` |
| Handler maps `Err(RecentError)` variants directly to problems | `inline_problem_mapping` |
| Handler maps a committed `Ok(Completion::Rejected)` to a 400 response | Pass |
| `Unauthenticated \| NotFound` explicitly maps to one problem | Pass |
| `_` maps every remaining local domain error to a 401 | `problem_catch_all` |
