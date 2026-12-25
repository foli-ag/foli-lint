#!/usr/bin/env bash
# Lint this deliberately broken app and compare every finding with the `//~`
# markers in its source: `//~ rule` for its own line, `//~^ rule` for the line above,
# one more `^` per line. Extra arguments go to `cargo check`.
set -euo pipefail
cd "$(dirname "$0")"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
overrides=src/intake/http/overrides.rs

# "file:line rule", sorted. Duplicates stay, so a rule that fires twice is a failure.
markers() {
  grep -HnoE '//~\^* .*' "$@" |
    awk -F: '{ up = gsub(/\^/, "", $3); sub(/^\/\/~ /, "", $3); print $1 ":" $2 - up " " $3 }' | sort
}

check() {
  # The expected compiler errors give Cargo status 101. Source or launcher
  # failures give 1, even when the compiler also emitted every expected lint.
  local status=0
  cargo foli-lint -- --message-format json "$@" >"$tmp/output" || status=$?
  if (( status != 101 )); then
    echo "expected compiler errors (status 101), got status $status" >&2
    exit 1
  fi

  # Keep all errors and foli warnings. Reject diagnostics we cannot locate.
  jq -r 'select(.reason == "compiler-message").message
    | (.code.code // "exception") as $code
    | select(.level == "error" or ($code | startswith("foli::")))
    | ((.spans[] | select(.is_primary)) // error(.message))
    | "\(.file_name):\(.line_start) \($code | ltrimstr("foli::"))"' "$tmp/output" | sort >"$tmp/actual"

  diff -u --label markers --label findings "$tmp/expected" "$tmp/actual" && return
  jq -r 'select(.reason == "compiler-message").message | select(.level == "error").rendered' "$tmp/output" >&2
  exit 1
}

find src -name '*.rs' ! -path "$overrides" >"$tmp/sources"
mapfile -t sources <"$tmp/sources"
# All targets, because test code must not be linted.
markers "${sources[@]}" >"$tmp/expected"
check --all-targets "$@"
markers "${sources[@]}" "$overrides" >"$tmp/expected"
check --features overrides "$@"
echo "every marked rule fired, and nothing else did"
