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

This builds and tests the launcher and driver, tests and lints the [notes API](anatomy.md), and builds the documentation in strict mode. Keep the launcher, driver, example, and their lockfiles in the checkout.

To build just the documentation, run `nix build .#docs`. The site goes into `result/`. A separate [publishing workflow](https://github.com/foli-ag/foli-lint/blob/main/.github/workflows/docs.yml) deploys it to GitHub Pages.
