# foli-lint

`cargo foli-lint` checks one Rust application package. It scans the source tree for layout and workflow violations, then uses a Bevy-style compiler driver to check stores, models, errors, HTTP and OpenAPI. See [coverage by rule](docs/coverage.md) for what the checks can and cannot detect.

Use the [foli-lint skill](skills/foli-lint/SKILL.md) to build an Axum feature from scratch or work through a diagnostic.

## Install

Follow the [installation guide](https://foli-ag.github.io/foli-lint/#install-from-cratesio) to install both `cargo-foli-lint` and `foli-lint-driver`. The driver needs the matching nightly compiler. Your application can stay on stable Rust.

## Try it from source (Nushell)

From the `foli-lint` root on x86_64 Linux with Nix flakes, run the full linter and tests on [the notes API](examples/notes-api), then start the server:

```nu
nix develop -c cargo foli-lint -- --manifest-path examples/notes-api/Cargo.toml --locked
nix develop -c cargo test --manifest-path examples/notes-api/Cargo.toml --locked
nix develop -c cargo run --manifest-path examples/notes-api/Cargo.toml --locked
```

In another Nushell session, create a note, list notes and inspect the OpenAPI document. Notes live in memory until you stop the server with Ctrl+C.

```nu
http post --content-type application/json http://127.0.0.1:3000/notes {text: 'buy milk'}
http get http://127.0.0.1:3000/notes
http get http://127.0.0.1:3000/openapi.json
```

With the packaged command on `PATH`, run from your application:

```nu
cargo foli-lint
```

One run applies every rule and reports all findings, so layout errors don't hide compiler findings. Any error fails the run; warnings stay warnings.

## Settings

List each application state type in `foli-lint.toml`, beside the package’s `Cargo.toml`:

```toml
aggregates = ["my_app::state::AppState"]
```

Use the **defining Rust path** of a struct, enum or union, not `crate::`, a dependency rename, alias or re-export. Aliases in the code being checked are fine. Without this list, `handler_state` is skipped, and `extractor_state` and `router_state_binding` have nothing to match.

In a workspace with several packages, choose one with `-p`. Put Cargo options after `--`: use `--manifest-path` to locate a different workspace, and `--lib`, `--bin NAME` or `--features` to select what Cargo compiles. The source checks always read all of `src/`.

Keep internal methods in `workflow.rs` or `store.rs`. For a distinct capability, add a [named subfeature](docs/structure.md#keep-a-method-or-add-a-subfeature) with its own roles instead of splitting production code into `workflow/<topic>.rs` or `store/<topic>.rs`.

The sole struct in [`workflow.rs`](docs/workflow.md) is the workflow. Remove old `foli::struct_in_workflow` markers. Additional structs are errors. If the file intentionally has no struct, put a [reasoned omission](docs/architecture.md#stable-rust-and-exceptions) on the parent `mod workflow;`. For layout exceptions, put [`foli-lint.toml`](docs/architecture.md#layout-exceptions) beside the selected package’s `Cargo.toml`.

Keep [store queries](docs/store.md#folistore_query_model) in the feature’s `sql/` directory. When SQLx proves zero or one output column, use `query_file_scalar!` without an exception. Remove old `foli::store_query_model` allows. Use `query_file_as!` for projections into the feature’s `model/mod.rs`. Inline SQL is still rejected.

See the [documentation](docs/index.md) for conventions and the [architecture](docs/architecture.md) for target selection and toolchain setup. A clean lint run does not replace tests of the assembled router, generated API or actual responses.

## Documentation site

Preview `docs/` at http://localhost:8000 while you edit:

```nu
nix develop -c zensical serve
```

`nix build .#docs` builds the site into `result/` and fails on broken links.

## License

[Apache-2.0](LICENSE)
