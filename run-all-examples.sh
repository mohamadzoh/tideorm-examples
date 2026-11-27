#!/usr/bin/env bash
# Run every example in examples/, stopping at the first failure.
# Pass cargo options through, e.g. `bash run-all-examples.sh --release`.
set -euo pipefail
cd "$(dirname "$0")"

names=$(
    for path in examples/*.rs examples/*/main.rs; do
        [ -e "$path" ] || continue
        case "$path" in
            */main.rs) basename "$(dirname "$path")" ;;
            *) basename "$path" .rs ;;
        esac
    done | sort
)

cargo build --examples "$@"
for name in $names; do
    echo "=> cargo run --example $name"
    cargo run -q --example "$name" "$@"
done
echo "All examples completed successfully."
