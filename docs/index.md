# Get started

`cargo foli-lint` checks the structure of your Axum app. It catches mistakes that compile, like a handler that starts a database transaction or a request type that silently accepts misspelled fields.

The rules assume a [feature-based layout](structure.md). If you use SQLx and Utoipa, foli-lint also checks where you run queries and how you describe your endpoints in OpenAPI.

## Install from crates.io

Use Cargo and rustup to install the command and its compiler driver. The driver needs a specific nightly compiler to inspect Rust types. Your app can stay on stable Rust. foli-lint runs only on Linux.

```nu
cargo install cargo-foli-lint --locked
rustup toolchain install nightly-2026-12-15 --profile minimal
rustup component add --toolchain nightly-2026-12-15 rustc-dev llvm-tools-preview
cargo +nightly-2026-12-15 install foli-lint-driver --locked
```

Set `FOLI_LINT_SYSROOT` to that nightly’s installation directory in each shell where you run the linter. In Nushell:

```nu
$env.FOLI_LINT_SYSROOT = (rustc +nightly-2026-12-15 --print sysroot)
```

Using Nix? You can [try the notes API without installing either crate](architecture.md#using-nix).

## Check your project

From your project root, next to `Cargo.toml`, run:

```nu
cargo foli-lint
```

That’s all you need for a single project. Errors fail the command. Warnings don’t. If your app doesn’t compile, fix the Rust errors and run the command again so the linter can check the types.

**Using a Cargo workspace or a monorepo?** See [how to select your app](architecture.md#workspaces-and-monorepos).

## Fix your first error

Suppose a client sends `{"text":"buy milk","id":42}` to `POST /notes`. The server assigns its own ID. If it silently ignores `42`, the client might try to fetch the wrong note later.

Here’s what foli-lint reports when the request type accepts extra fields:

```text
error: JSON request `CreateNote` does not reject unknown fields
 --> src/notes/http/model.rs:5:1
  |
5 | pub(crate) struct CreateNote {
  | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^
  ...
  = note: `#[deny(foli::http_unknown_fields)]` on by default
```

Add `#[serde(deny_unknown_fields)]` to the **request** type and rerun the command:

```rust
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateNote {
    /// Text to save. Include at least one non-whitespace character.
    pub(super) text: String,
}
```

Now the server rejects the extra field. If your protocol needs to accept new fields, [document that exception on the type](http/model.md#open-objects).

The last line names the rule, `foli::http_unknown_fields`. Look it up in [Rule coverage](coverage.md#http-models) to see what the linter can detect and what you still need to test.

## Configure your application

If you see `skipping application state checks`, tell foli-lint which type you pass to the router as shared state. Create `foli-lint.toml` next to your app’s `Cargo.toml`:

```toml
aggregates = ["my_api::state::AppState"]
```

This example assumes your project is named `my-api` and you define `AppState` in `src/state.rs`. Use the crate name (`my_api`) and the path to the definition, not `crate::`, an alias, or a re-export. If you have several application states, list each one.

With this setting, foli-lint can flag a handler that asks for all of `AppState` when it only needs [one workflow](http/handler.md#extract-the-workflow).

## Try the notes API

The [notes API](https://github.com/foli-ag/foli-lint/tree/main/examples/notes-api) stores notes in memory, so you don’t need a database. From a checkout of the foli-lint repository, enter the example project and run:

```nu
cd examples/notes-api
cargo foli-lint
cargo test --locked
```

Both commands should pass. [Follow a request](anatomy.md) to see how the app creates a note, rejects invalid input, and documents both outcomes.
