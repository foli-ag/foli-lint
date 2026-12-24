# Errors

A session lookup fails because the session doesn’t exist. Should the client get a 404 or a 401?

It depends on the operation. Someone revoking a specific session can use a 404 to learn that it’s already gone. Someone presenting an invalid session cookie only needs to know that they must sign in. The lookup is the same. What you tell the caller is different.

## Describe the failure in the domain

Define the error and conversions **into** it in the feature’s `error.rs`. Leave out HTTP status codes so that the same error works for both operations.

```rust
// src/session/error.rs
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

`foli::domain_error_location` looks for implementations of `std::error::Error`, including derives. A unit struct named `InvalidAddress` can be an error. An ordinary outcome enum with a `Rejected` variant doesn’t become one just because of its name.

## Choose a public response for each failure

Put the problem enum and its conversion in the **receiving** feature’s `http/error.rs`. That’s where a reader can see everything this endpoint might disclose.

```rust
// src/session/http/error.rs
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

The authentication endpoint can use a different problem type and group two variants in one arm:

```rust
RevocationError::Unauthenticated | RevocationError::NotFound => {
    AuthenticationError::AuthenticationRequired.into()
}
```

Spell out the alternatives. With `_ => ...`, adding a new failure later would silently give it the same public response. An explicit match on a local exhaustive enum makes the compiler ask you to decide. External, non-exhaustive errors may still need a fallback.

## Keep private causes private

If the problem type accepts `anyhow::Error`, mark exactly one unit variant `#[problem(internal)]` and give it a 5xx status. Choose the status that fits the endpoint. A validation-only problem like [`CreateNoteError`](anatomy.md#what-comes-back) needs no internal variant.

Use `cause.into()` or `Problem::from(cause)` to preserve the original error for diagnosis. Returning a bare `Unavailable` loses that cause. Copying its display or debug text into the public title, detail, or instance could expose private data.

Test this with a distinctive fake error message. Check that you can trace the failure internally and that the message appears in neither the response nor the generated OpenAPI document.

## Propagate errors from the handler

Once the conversion exists, the handler can use `?`:

```rust
sessions.revoke(&owner, target).await?;
Ok(NoContent)
```

If a handler matches every `Err` variant just to pick a problem, move that match into the conversion. Other handlers returning the same problem type can reuse it.

It’s still fine to handle invalid request input or match a successful workflow outcome. For example, a workflow can [commit a failed attempt](workflow.md#commit-related-changes-together) and return `Ok(Completion::Rejected)`. The handler can then tell the client that the attempt failed.
