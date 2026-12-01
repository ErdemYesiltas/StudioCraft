#!/bin/sh
set -eu

cd "$(dirname "$0")"
if [ "$(uname -s)" != Darwin ]; then
    echo "macOS paketi Xcode araçlarıyla Mac üzerinde oluşturulur." >&2
    exit 1
fi

if [ -x "$PWD/target/toolchain/cargo/bin/cargo" ]; then
    export RUSTUP_HOME="$PWD/target/toolchain/rustup"
    export CARGO_HOME="$PWD/target/toolchain/cargo"
    PATH="$CARGO_HOME/bin:$PATH"
fi
export PATH="$PATH:$HOME/.local/node/bin:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin"
export MACOSX_DEPLOYMENT_TARGET=14.0

python3 prepare-craft-apps.py
SPINE_STUDIO_DIR="${SPINE_STUDIO_PATH:-$PWD/../../Spine Studio}"
SPINE_VERSION="$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$SPINE_STUDIO_DIR/Info.plist")"
SPINE_ASSETS="target/craft-apps/spine-studio-web-$SPINE_VERSION"
node "$SPINE_STUDIO_DIR/build.mjs" "$SPINE_ASSETS"
BITMAPFONTCRAFT_DIR="${BITMAPFONTCRAFT_PATH:-$PWD/../../FontsCraft}"
BITMAPFONTCRAFT_VERSION="$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$BITMAPFONTCRAFT_DIR/Info.plist")"
node "$BITMAPFONTCRAFT_DIR/build.mjs" "target/craft-apps/bitmapfontcraft-web-$BITMAPFONTCRAFT_VERSION"
TRANSLATIONCRAFT_DIR="${TRANSLATIONCRAFT_PATH:-$PWD/../../TranslationCraft}"
TRANSLATIONCRAFT_VERSION="$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$TRANSLATIONCRAFT_DIR/Info.plist")"
node "$TRANSLATIONCRAFT_DIR/build.mjs" "target/craft-apps/translationcraft-web-$TRANSLATIONCRAFT_VERSION"
cargo build --locked --release

VERSION="$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' Info.plist)"
ARCH="$(uname -m)"
DIST="$PWD/../dist"
mkdir -p "$DIST"
STAGING="$(mktemp -d "$DIST/.package.XXXXXXXX")"
trap 'rm -rf "$STAGING"' EXIT
BUNDLE="$STAGING/StudioCraft.app"
mkdir -p "$BUNDLE/Contents/MacOS" "$BUNDLE/Contents/Resources"
cp target/release/studiocraft "$BUNDLE/Contents/MacOS/studiocraft"
cp Info.plist "$BUNDLE/Contents/Info.plist"
mkdir "$BUNDLE/Contents/Resources/CraftApps"
python3 - <<'ASSETS' | while IFS= read -r package; do
import json
from pathlib import Path

for app in json.loads(Path("craft-apps.json").read_text()):
    print(f'{app["id"]}-web-{app["version"]}')
ASSETS
    cp -R "target/craft-apps/$package" "$BUNDLE/Contents/Resources/CraftApps/"
done
find "$BUNDLE/Contents/Resources/CraftApps" -name .release-sha256 -delete
codesign --force --sign - "$BUNDLE"
codesign --verify --strict "$BUNDLE"

ZIP="StudioCraft-$VERSION-macos-$ARCH.zip"
ditto -c -k --keepParent "$BUNDLE" "$STAGING/$ZIP"
mv -f "$STAGING/$ZIP" "$DIST/$ZIP"
if [ -d "$DIST/StudioCraft.app" ]; then
    mv "$DIST/StudioCraft.app" "$STAGING/previous.app"
fi
mv "$BUNDLE" "$DIST/StudioCraft.app"
echo "$DIST/$ZIP"
