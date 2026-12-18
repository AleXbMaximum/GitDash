#!/bin/zsh
# Build the same release configuration as "build native" in a standalone checkout.
set -euo pipefail
root="${0:A:h:h:h:h}"
cd "$root"
[[ $(uname -m) == arm64 ]] || { print -u2 "GitDash requires Apple silicon."; exit 1; }
export GITDASH_SIGN_IDENTITY="${GITDASH_SIGN_IDENTITY:--}"
export DEVELOPER_DIR="${DEVELOPER_DIR:-$(xcode-select -p)}"
export GITDASH_DERIVED_DATA="$root/mac/.generated/builder/DerivedData"
export GITDASH_SOURCE_PACKAGES="$root/mac/.generated/builder/SourcePackages"
unset CARGO_TARGET_DIR
zsh mac/scripts/build.sh app release
app="$GITDASH_DERIVED_DATA/Build/Products/Release/GitDash.app"
codesign --verify --deep --strict "$app"
version=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")
[[ "$version" == $(node -p 'require("./app/package.json").version') ]] || {
  print -u2 "Version mismatch between the desktop apps."
  exit 1
}
for binary in GitDash gitdash-engine; do
  lipo -verify_arch arm64 "$app/Contents/MacOS/$binary"
done
out="$root/tools/builder/out/installers"
mkdir -p "$out"
stage=$(mktemp -d "$out/.dmg.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/image"
ditto --noextattr --noqtn "$app" "$stage/image/GitDash.app"
cp LICENSE "$stage/image/LICENSE.txt"
ln -s /Applications "$stage/image/Applications"
codesign --verify --deep --strict "$stage/image/GitDash.app"
diskutil image create from --volumeName GitDash --format UDZO "$stage/image" "$stage/GitDash.dmg"
hdiutil verify "$stage/GitDash.dmg"
dest="$out/GitDash-$version-macos-arm64.dmg"
mv "$stage/GitDash.dmg" "$dest"
shasum -a 256 "$dest"
