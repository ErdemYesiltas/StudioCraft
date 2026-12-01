#!/bin/sh
set -eu

cd "$(dirname "$0")"

if [ "$#" -eq 0 ] && [ -d ../dist/StudioCraft.app ]; then
    exec /usr/bin/open ../dist/StudioCraft.app
fi

if [ -x "$PWD/target/toolchain/cargo/bin/cargo" ]; then
    export RUSTUP_HOME="$PWD/target/toolchain/rustup"
    export CARGO_HOME="$PWD/target/toolchain/cargo"
    PATH="$CARGO_HOME/bin:$PATH"
fi

# Finder may start this script without the directories added by a login shell.
PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
export PATH

if ! command -v cargo >/dev/null 2>&1; then
    printf '%s\n' \
        'StudioCraft derlenemedi. Mac bu oturumda Rust derleme aracı Cargo’yu bulamıyor.' \
        'Rust kurulum sayfası https://www.rust-lang.org/tools/install' \
        'Kurulumdan sonra StudioCraft.command dosyasını yeniden aç.' >&2
    exit 1
fi

if [ "${1:-}" = "--build" ]; then
    exec cargo build --locked --release --bin studiocraft
fi

if [ "$(uname -s)" = Darwin ]; then
    python3 prepare-craft-apps.py
fi
exec cargo run --locked --release --bin studiocraft -- "$@"
