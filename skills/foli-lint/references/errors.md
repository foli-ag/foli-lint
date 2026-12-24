# HTTP problems
- Keep domain `Error` implementations and conversions into them in `notes/error.rs`.
- Derive `sebs_problem::Problem` in `notes/http/error.rs`; omit 5xx for validation alone.
- Map the lone `EmptyText` failure with `.map_err(|_| CreateNoteError::EmptyText)?`.
- Return 422 `application/problem+json`: “Note text must not be blank”.
- Implement `From<CreateError> for Problem<CreateNoteError>` in the destination's `http/error.rs`.
- Match local variants explicitly; group with `|`. Propagate with `?` in handlers.
- For `anyhow::Error`, mark exactly one 5xx unit variant `#[problem(internal)]`.
- Preserve `Internal(cause) => cause.into()`; never expose cause text.
