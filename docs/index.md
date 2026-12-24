# Get started

`cargo foli-lint` checks that an Axum application keeps a predictable structure: where files live, who owns a transaction, how errors reach clients and what OpenAPI promises. One command reports every finding, usually with the fix, so an LLM or a person can act on it directly.

## Run it

You need x86_64 Linux and Nix with flakes. From a checkout of this repository, lint the example application:

```sh
nix develop -c cargo foli-lint -- --manifest-path examples/notes-api/Cargo.toml --locked
```

The example is clean, so the command succeeds. In your own application, with `cargo-foli-lint` on `PATH`, no options are needed:

```sh
cargo foli-lint
```

Errors fail the run; warnings don't. If the workspace has several packages, choose one with `-p`.

## Read a finding

Remove `#[serde(deny_unknown_fields)]` from the example's `CreateNote` and run the command again:

```text
error: JSON request `CreateNote` does not reject unknown fields
 --> src/notes/http/model.rs:5:1
```

Each finding names a rule, here `foli::http_unknown_fields`. Look it up in [rule coverage](coverage.md) to see what the check can and cannot detect.

## Configure your application

Declare the `foli_lint` cfg in `Cargo.toml`, so exceptions don't cause warnings in normal builds:

```toml
[lints.rust]
unexpected_cfgs = { level = "warn", check-cfg = ["cfg(foli_lint)"] }
```

List your application state types in `foli-lint.toml`, beside `Cargo.toml`. Use the path where each type is defined:

```toml
aggregates = ["my_app::state::AppState"]
```

## Learn the conventions

Start with the [anatomy of an Axum app](anatomy.md) for what each piece is responsible for, and [why this suits LLMs](llms.md). Then read the page for the file you are writing. Pages titled "proposed rules" describe the agreed policy, not a guarantee that every case is enforced.

| You are writing | Read |
| --- | --- |
| A use case | [Workflows](workflow.md) |
| Domain types | [Models](model.md) |
| SQL and transactions | [Stores](store.md) |
| Failures | [Errors](error.md) |
| An endpoint | [Handlers](http/handler.md), [routers](http/router.md) and [OpenAPI](open-api.md) |
| Requests and responses | [HTTP models](http/model.md), [extractors](http/extractor.md) and [responses](http/response.md) |
