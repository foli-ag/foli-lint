# How foli-lint runs

Foli uses a Bevy-style Cargo launcher and a separate `rustc_driver` executable. The launcher can find an undeclared file that rustc never opens. The compiler can distinguish a SQLx transaction call from an unrelated method named `begin`.

## Execution

1. **Select the package.** The stable launcher (`src/main.rs`) uses `cargo metadata --no-deps --format-version 1` to find one workspace member, its manifest directory and its binaries.
2. **Check authored source.** `src/layout.rs` and `src/workflow.rs` each scan the selected package once per run, even on a warm Cargo build. Both report findings before the compiler checks start. They parse Rust with `syn`, without expanding macros or evaluating which cfg combinations are possible. Source failures do not stop the run, but make it exit with a failure status.
3. **Check compiled code.** The launcher then runs the pinned Cargo’s `check` with `RUSTC_WORKSPACE_WRAPPER` set to `foli-lint-driver`. It returns Cargo’s status, or 1 if a source check failed. A missing driver is an error, not a fallback to source checks.

The driver (`driver/src/main.rs`) enables Foli only for selected primary-package library and binary compilations, not dependencies or build scripts. Cargo determines active targets, features and cfgs. Each compiler invocation sees one crate; there is no workspace-wide call graph. `driver/src/lints/mod.rs` registers the late passes by concept.

`driver/src/lints/groups.rs` registers four rustc tool groups for use in lint attributes, e.g. `foli::correctness`. Each pass must declare every lint it emits, including checks delegated to helpers: rustc may skip a pass whose lints are all allowed. Obsolete store projection overrides and invalid JSON exceptions are hard errors, regardless of local `allow` attributes. The three source checks are not compiler lints and cannot be disabled with a group attribute.

Each configured aggregate must resolve in each checked target or its dependencies. A path naming a different binary in the selected package is validated only when that binary is checked. If a library and binary share a crate name, define shared state in the library. Include the relevant `--bin` target to check binary-only types.

## Layout exceptions

Use the selected package’s `foli-lint.toml`, not a Rust attribute:

```toml
[[structure.exceptions]]
path = "src/scalar.html"
reason = "Embedded API documentation page"
```

Paths start with `src/` and use `/`. A single `*` stays within a component, `**` as a whole component spans zero or more directories, and a trailing `/` covers a subtree. Each exception needs a nonblank reason and must excuse an actual layout violation. Module ownership, workflows and typed checks still apply. See [structure](structure.md) for more patterns.

## Stable Rust and exceptions

Declare the cfg as **expected**, not enabled, in the application’s `Cargo.toml`. Merge it into the existing lint settings, preserving the project’s lint level. For inherited lints, use the workspace’s `[workspace.lints.rust]` instead.

```toml
[lints.rust]
unexpected_cfgs = { level = "warn", check-cfg = ["cfg(foli_lint)"] }
```

The sole authored struct in [`workflow.rs`](workflow.md) needs no marker. If the file intentionally contains no struct, put the exception on its owning declaration in the parent module:

```rust
#[cfg_attr(foli_lint, allow(
    foli::missing_workflow,
    reason = "This module extends the parent workflow"
))]
mod workflow;
```

Stable builds leave the guard off. The source checker reads it as written. The driver sets `foli_lint`, declares it to rustc and registers the `foli` tool for selected compilations. **Do not add tool registration or nightly feature attributes to the application.** Bare tool attributes in the [convention pages](index.md#learn-the-conventions) are not stable-ready syntax.

The launcher validates workflow exceptions independently of rustc. An omission becomes stale when a struct is declared; multiple workflows cannot be suppressed. The typed suite rejects obsolete [store projection](store.md) overrides and validates [open JSON input](http/model.md) exceptions. It is not a universal validator for lint overrides.

## Toolchain and rebuilds

The Nix package pairs the stable launcher (Rust 1.100.1) with the driver and matching `nightly-2026-12-15` sysroot pinned by `driver/rust-toolchain.toml`. For an unpackaged launcher, set `FOLI_LINT_SYSROOT` to that toolchain and `FOLI_LINT_DRIVER` to the executable, or place `foli-lint-driver` beside the launcher.

Only the lint subprocess gets the compiler wrapper and disabled incremental compilation. The driver records the package, aggregates, binary names and driver executable in compiler dependency information so Cargo can invalidate cached checks. Normal builds keep their own toolchain.

See [rule coverage](coverage.md) for framework-specific limits. Test [router assembly](http/router.md#assembly-checks), [generated operations](open-api.md#generated-contract-checks) and [response behavior](http/response.md#contract-tests-and-acceptance-cases) in the application.
