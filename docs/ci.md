# Continuous integration

## Check your application

After [installing foli-lint](index.md#install-from-cratesio) in CI, run these commands from your project root:

```nu
cargo foli-lint
cargo test
```

If a Cargo feature changes which endpoints you ship, [check each configuration](architecture.md#single-project) and test the [assembled router](http/router.md#assembly-checks). The source scan sees disabled files, but the compiler only checks the code you build.

### Workspaces and monorepos

For a Cargo workspace with several packages, run the checks once per app. For example, to check a package named `my-api`:

```nu
cargo foli-lint -p my-api
cargo test -p my-api
```

For a monorepo with independent projects, set the job’s working directory to the app’s directory and use the single-project commands. You can also [pass a manifest path](architecture.md#monorepo-with-independent-projects).

## Reproduce foli-lint’s own CI

The [repository workflow](https://github.com/foli-ag/foli-lint/blob/main/.github/workflows/foli-lint.yml) runs on pull requests, pushes to `main`, and manual dispatch. From the repository root on x86_64 Linux with Nix flakes, run:

```nu
nix flake check --no-update-lock-file --print-build-logs
```

This builds and tests the launcher and driver, checks their formatting and Clippy lints, tests and lints the [notes API](anatomy.md), and builds the documentation in strict mode. Keep the launcher, driver, example, and their lockfiles in the checkout.

It also lints [`tests/rules`](https://github.com/foli-ag/foli-lint/tree/main/tests/rules), an app that breaks every compiler rule on purpose. A `//~ rule_name` comment marks each line that must trigger a rule (`//~^` points at the line above), and the check fails if any finding is missing or unexpected. When you add or change a rule, update that app. To run only this check:

```nu
nix develop -c tests/rules/check.sh
```

To build just the documentation, run `nix build .#docs`. The site goes into `result/`. A separate [publishing workflow](https://github.com/foli-ag/foli-lint/blob/main/.github/workflows/docs.yml) deploys it to GitHub Pages.

## Publish a release to crates.io

The `foli-lint` workflow publishes two crates from the same commit: `foli-lint-driver` first, then `cargo-foli-lint`. **Publishing a GitHub Release triggers the upload.** Pushing a tag alone, saving a draft, or running the workflow manually won’t upload anything.

### First release

1. Create a GitHub environment named `release`. Restrict deployments to release tags (`v*`), protect those tags, and require reviewer approval where available.
2. Create a short-lived crates.io token with permission to publish new crates. Save it as the `CRATES_IO_BOOTSTRAP_TOKEN` secret **in that environment**. Don’t put it in the repository or a workflow file.
3. Follow the release steps below. Once both crates exist, configure [Trusted Publishing](https://crates.io/docs/trusted-publishing) on **each** crate. Use repository `foli-ag/foli-lint`, workflow filename `foli-lint.yml`, and environment `release`.
4. Delete the environment secret and revoke the bootstrap token. While the secret exists, the workflow uses it instead of requesting a short-lived token.

### Release steps

1. Set the same version in `Cargo.toml` and `driver/Cargo.toml`. Update both lockfiles. If the driver toolchain changed, update the [install instructions](index.md#install-from-cratesio) too.
2. Merge the changes. In GitHub Actions, run **foli-lint** manually on the release commit’s branch. Check that the flake checks and both `cargo publish --dry-run` commands pass.
3. Publish a GitHub Release for that commit. Use a tag like `v0.1.0` for crate version `0.1.0`. The workflow checks the tag against both manifests and repeats the checks before requesting deployment approval. Publishing a GitHub prerelease also triggers this workflow, so use a prerelease version in both manifests.
4. Approve the deployment if prompted. Confirm that both crates show the expected version on crates.io.

The two uploads are separate. If the driver succeeds and the launcher fails, check the registry before retrying. Don’t retag the release or upload the same driver version again. If the failure was temporary, an authorized maintainer can publish just the missing launcher from a clean checkout of the exact tag with `nix develop -c cargo publish --locked`. If the source needs a fix, cut a new version of both crates.
