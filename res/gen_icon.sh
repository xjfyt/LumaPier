#!/bin/sh
set -eu
manifest="$(dirname "$0")/../tools/brand-icons/Cargo.toml"
exec cargo run --locked --manifest-path "$manifest" -- "$@"
