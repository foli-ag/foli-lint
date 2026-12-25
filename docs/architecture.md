# How it runs

`cargo foli-lint` looks at your app twice. First it reads the files on disk. Then it asks the Rust compiler about the code that Cargo builds. That’s why it can find both a forgotten `helpers.rs` and a call to SQLx through a type alias.

## Single project

Run `cargo foli-lint` next to your `Cargo.toml`. The command finds your app and reads `foli-lint.toml` from the same directory if it exists.

To pass options to `cargo check`, put them after `--`. For example, if you have an optional `email` feature:

```nu
cargo foli-lint -- --features email
```

You can also select a target with `--lib` or `--bin NAME`. These options change what the compiler sees. They don’t narrow the source scan.

## Workspaces and monorepos

What matters is whether the apps share a Cargo workspace, not whether they share a Git repository.

### Cargo workspace with several packages

Select the app with `-p` or `--package` **before** `--`. Use the `name` under `[package]` in the app’s `Cargo.toml`, even if its directory has a different name.

```nu
cargo foli-lint -p my-api
cargo foli-lint -p my-api -- --features email
```

You still need `-p` inside a member’s directory because `cargo metadata` sees the whole workspace. Run `cargo foli-lint` once per app. Put each app’s `foli-lint.toml` beside its own `Cargo.toml`, not next to a workspace-only manifest.

### Monorepo with independent projects

If each app has its own Cargo project, run `cargo foli-lint` in the app’s directory as usual. From the repository root, you can instead point Cargo at the app’s manifest:

```nu
cargo foli-lint -- --manifest-path services/api/Cargo.toml
```

No `-p` is needed unless that manifest belongs to a workspace with several packages.

## What each pass sees

**Source checks** run every time, even when Cargo has nothing to rebuild. The launcher parses Rust files under `src/` with `syn`. It checks [the layout](structure.md) and [workflow declarations](workflow.md), including undeclared files and disabled `cfg` branches. It doesn’t expand macros or work out which branches can compile together.

**Compiler checks** run through `foli-lint-driver`, which wraps rustc during `cargo check`. The driver enables the lints for the selected package’s library and binary targets. Tests, dependencies, and build scripts don’t get the lints. Each invocation sees one crate, so it can resolve a method call but can’t follow every call across a workspace.

The launcher still starts the compiler after a source finding. If Rust can’t compile the app, fix those errors and rerun the command to get the remaining findings. A source error gives exit status 1. Otherwise the launcher returns Cargo’s status. Warnings alone don’t fail the run.

## Application state

[Configure `aggregates`](index.md#configure-your-application) with the defining paths of the structs, enums, or unions that hold application state. Don’t use a renamed dependency, type alias, or re-export in the configuration. You can still use aliases in the code.

Without that list, the driver skips `handler_state`, and `extractor_state` and `router_state_binding` have no aggregate types to match.

Each path must resolve in the target being checked or one of its dependencies. The driver defers a path for a different binary in the package until it checks that binary. Use `--bin NAME` to check binary-only state. If a library and binary share a crate name, define their shared state in the library.

## Layout exceptions

Use your app’s `foli-lint.toml` for files that don’t fit the layout. Rust lint attributes can’t change which files the launcher accepts.

```toml
[[structure.exceptions]]
path = "src/scalar.html"
reason = "The server embeds this page to display the API documentation."
```

See [layout patterns](structure.md#layout-exceptions) for matching a group of files or an entire directory.

## Stable Rust and exceptions

Ordinary Rust builds don’t know about the `foli` tool. Guard exceptions with `cfg_attr(foli_lint, ...)` so only the driver enables them. For example, this [workflow exception](workflow.md#when-theres-no-workflow-struct) belongs in the parent module:

```rust
#[cfg_attr(foli_lint, allow(
    foli::missing_workflow,
    reason = "This module extends the parent workflow"
))]
mod workflow;
```

Tell Cargo to **expect** that cfg in `Cargo.toml`:

```toml
[lints.rust]
unexpected_cfgs = { level = "warn", check-cfg = ["cfg(foli_lint)"] }
```

If you already configure `unexpected_cfgs`, add the entry to the existing list and keep your lint level. If your app inherits lint settings from a Cargo workspace, edit `[workspace.lints.rust]` instead.

Don’t enable `foli_lint` yourself or add nightly feature attributes to your app. The driver sets the cfg and registers the tool. The source checker reads the guarded workflow exception directly.

You can use the four [compiler lint groups](coverage.md) in lint attributes, but you can’t disable the three source checks as a group. Some exceptions have additional restrictions: [open JSON objects](http/model.md#open-objects) need a reason on the type, and [store query results](store.md#folistore_query_model) don’t accept overrides.

## Using Nix

On x86_64 Linux with Nix flakes, you can try the [notes API](anatomy.md) without a global install. From the root of the foli-lint repository, run:

```nu
nix develop -c cargo foli-lint -- --manifest-path examples/notes-api/Cargo.toml --locked
nix develop -c cargo test --manifest-path examples/notes-api/Cargo.toml --locked
nix develop -c cargo run --manifest-path examples/notes-api/Cargo.toml --locked
```

The last command starts the server. [Send it a request](anatomy.md#try-it-yourself) from a second terminal.

## Toolchain and rebuilds

The Nix package includes a stable launcher (Rust 1.100.1), the driver, and the matching `nightly-2026-12-15` compiler from `driver/rust-toolchain.toml`.

For a [Cargo installation](index.md#install-from-cratesio), `FOLI_LINT_SYSROOT` must point to that nightly’s sysroot. The launcher looks for `foli-lint-driver` beside its own executable. If you installed it elsewhere, set `FOLI_LINT_DRIVER` to the executable’s path. A missing driver is an error; the command won’t silently skip the compiler checks.

The launcher sets `RUSTC_WORKSPACE_WRAPPER` and disables incremental compilation only for the lint run. The driver records the selected package, aggregate paths, binary names, and driver executable in rustc’s dependency information so Cargo can invalidate cached checks when they change.
