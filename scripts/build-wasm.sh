#!/bin/sh
# SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Builds the engine for the browser (docs/DESIGN-web-demo.md): WASI (wasm32-wasip1), the `web` feature, the `wasm` profile, with
# Moonglow's patched copy (scripts/wasm/patches.toml). The C and C++ in Moonglow (zstd, glslang, the NWScript compiler) build
# with wasi-sdk: WASI_SDK names its folder, else it is downloaded into target/wasi-sdk.
# Output: target/wasm32-wasip1/wasm/landscaper.wasm, and its size with brotli (scripts/wasm-size.mjs, which fails over the limit).
set -eu
cd "$(dirname "$0")/.."
version=34
sdk=${WASI_SDK:-target/wasi-sdk/wasi-sdk-$version.0-x86_64-linux}
if [ ! -x "$sdk/bin/clang" ]; then
    mkdir -p target/wasi-sdk
    # (To a file, then unpacked: a retried download never reaches tar half-written.)
    curl -sSfL --retry 5 --retry-all-errors --retry-delay 5 -o target/wasi-sdk/sdk.tar.gz \
        "https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-$version/wasi-sdk-$version.0-x86_64-linux.tar.gz"
    tar -xzf target/wasi-sdk/sdk.tar.gz -C target/wasi-sdk && rm target/wasi-sdk/sdk.tar.gz
fi
sdk=$(cd "$sdk" && pwd)
rustup target add wasm32-wasip1 > /dev/null
export CC_wasm32_wasip1="$sdk/bin/clang" CXX_wasm32_wasip1="$sdk/bin/clang++" AR_wasm32_wasip1="$sdk/bin/llvm-ar"
export CFLAGS_wasm32_wasip1="--sysroot=$sdk/share/wasi-sysroot"
# (No C++ exceptions: WASI has none to unwind, and the NWScript compiler throws none.)
export CXXFLAGS_wasm32_wasip1="--sysroot=$sdk/share/wasi-sysroot -fno-exceptions"
export CARGO_TARGET_WASM32_WASIP1_RUSTFLAGS="-L native=$sdk/share/wasi-sysroot/lib/wasm32-wasip1/noeh -l static=c++abi"
# The patches change Cargo.lock's sources: the browser build locks into a copy, so the native lock stays as it is.
cp Cargo.lock target/Cargo.lock.native
trap 'cp target/Cargo.lock.native Cargo.lock' EXIT
set -- --config scripts/wasm/patches.toml
cargo build --target wasm32-wasip1 --profile wasm --features web "$@"
node scripts/wasm-size.mjs target/wasm32-wasip1/wasm/landscaper.wasm
