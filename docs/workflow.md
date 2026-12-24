# Workflows

The sole authored struct in a feature’s `workflow.rs` is its workflow. No marker, naming convention, particular fields or visibility are required.

```rust
// account/deletion/workflow.rs
pub(crate) struct Deletions {
    pub sessions: Sessions,
    pub recovery_days: NonZeroU32,
}
```

Remove old `allow(foli::struct_in_workflow, ...)` markers, including their `cfg_attr` wrapper if it would otherwise be empty. The source checker reports them as unused exceptions. They cannot select one struct over another.

A feature without use cases need not have a `workflow.rs` at all. The following source rules apply when the file exists, even if it is inactive or undeclared.

## `foli::multiple_workflows`

Keep only the workflow struct in the file. Move domain models to `model/mod.rs` and give a distinct workflow its own subfeature. Each additional struct is an error with a note pointing to the first declaration. This rule cannot be suppressed.

Count all authored structs, including nested and function-local declarations and mutually exclusive cfg branches. The source checker does not expand macros. The [HTTP construction check](http/handler.md#folihandler_workflow_construction) uses the resolved definition of the sole compiled, non-generated struct in that file, including through aliases and re-exports.

## `foli::missing_workflow`

A `workflow.rs` with no struct is an error, even if it contains other items. If the file deliberately omits the workflow, document why on the owning external module declaration in its parent:

```rust
// account/deletion/mod.rs
#[cfg_attr(
    foli_lint,
    allow(
        foli::missing_workflow,
        reason = "This module extends the parent feature's workflow"
    )
)]
mod workflow;
```

Use [the stable Rust guard](architecture.md#stable-rust-and-exceptions) for normal builds. The source checker also understands a direct `allow`. End the list with one nonblank reason string literal. An `expect`, an inner attribute, a redirected or inline module, or an exception elsewhere cannot authorize the omission. Duplicate exceptions are errors. Remove the exception as soon as the file declares a struct.
