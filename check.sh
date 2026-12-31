#!/bin/sh
set -eu
cargo fmt --check
package_files=$(cargo package --locked --allow-dirty --list)
if printf '%s\n' "$package_files" | grep -Ei '(^resources/|^\.env|\.(ttf|otf|ttc|pdf)$)'; then
    echo "Keep private resources out of Cargo.toml include" >&2
    exit 1
fi
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
if [ -z "${PAGEX_RESOURCES:-}" ] && [ -d resources/fonts ]; then
    PAGEX_RESOURCES=resources
fi
if [ -n "${PAGEX_RESOURCES:-}" ]; then
    python3 tests/check_service.py "${CARGO_TARGET_DIR:-target}/release/pagex" "$PAGEX_RESOURCES"
else
    echo "Skipped PDF service integration tests (set PAGEX_RESOURCES)" >&2
fi
