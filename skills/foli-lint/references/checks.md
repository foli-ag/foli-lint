# Checks
- Run in the app package (e.g. `examples/notes-api`). One run reports every finding.
- Pick a package with `-p` only when the workspace has several. Pass Cargo flags after `--`.
- List each state type's defining path in `foli-lint.toml`: `aggregates = ["notes_api::state::AppState"]`.
- Expect findings in inactive and undeclared `src/` files too.
- Declare `cfg(foli_lint)` in Cargo's `unexpected_cfgs` check-cfg; never enable it.

```nu
cargo foli-lint
cargo test -p notes-api --test http
```
