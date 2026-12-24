# Linter CI

[The workflow](https://github.com/foli-ag/foli-lint/blob/main/.github/workflows/foli-lint.yml) runs on pull requests, pushes to `main` and manual dispatch once this repository is hosted on GitHub with Actions enabled. Reproduce it from the repository root on x86_64 Linux:

```nu
nix flake check --no-update-lock-file --print-build-logs
```

Include the launcher, driver, example and their lockfiles in the checkout. The flake checks run the unit tests, then test and lint the [notes API](https://github.com/foli-ag/foli-lint/tree/main/examples/notes-api). They do not publish an artifact.
