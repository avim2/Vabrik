#!/usr/bin/env bash
# the bundled toolchain; e.g. ./cargo.sh check --no-default-features
export RUSTUP_HOME='D:\Vabrik\runtime\rust\rustup' CARGO_HOME='D:\Vabrik\runtime\rust\cargo'
exec /d/Vabrik/runtime/rust/cargo/bin/cargo.exe "$@"
