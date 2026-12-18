#!/bin/zsh
# Builds the SwiftUI GitDash from the Rust library up.
#
#   mac/scripts/build.sh app [debug|release]       every step below, in order
#   mac/scripts/build.sh test                      the Swift package's tests (debug library)
#
# One step each, in the order `builder.command build native` runs them:
#   engine                  the release engine
#   ffi [debug|release]     the Rust library, packed for Swift
#   project                 the Xcode project, from project.yml
#   xcode [debug|release]   the app bundle, unsigned, with the engine copied in; a release one
#                           refuses while the surface ledger has anything pending
#   sign [debug|release]    the engine, then the app around it
#
# The Swift binding itself comes from `npm run bindings` and is committed. Release builds use the
# workspace's `native-release` profile, which unwinds so that a Rust panic reaches Swift.
# CARGO_TARGET_DIR and GITDASH_DERIVED_DATA move the build output, and GITDASH_SOURCE_PACKAGES the
# Swift package checkouts; GITDASH_SIGN_IDENTITY names the certificate to sign with.
set -euo pipefail

mac="${0:A:h:h}"
repo="${mac:h}"
client="$mac/Client"
ffi="$client/.ffi"
export DEVELOPER_DIR="${DEVELOPER_DIR:-$(xcode-select -p)}"
target_dir="${CARGO_TARGET_DIR:-$repo/app/src-tauri/target}"
engine_target_dir="${CARGO_TARGET_DIR:+$CARGO_TARGET_DIR-core}"
engine_target_dir="${engine_target_dir:-$repo/core/target}"
derived="${GITDASH_DERIVED_DATA:-$mac/.generated/DerivedData}"
packages="${GITDASH_SOURCE_PACKAGES:-$mac/.generated/SourcePackages}"
triple=aarch64-apple-darwin
app_name="GitDash"

say() { print -r -- "▸ $*"; }

profile_of() {
  case "${1:-debug}" in
    debug) print dev ;;
    release) print native-release ;;
    *) print -u2 "Unknown configuration: $1 (debug or release)"; exit 2 ;;
  esac
}

# Copies only when the bytes differ, so an unchanged library keeps the framework as it is.
build_ffi() {
  local profile
  profile=$(profile_of "${1:-debug}")
  say "Rust library ($profile)"
  export MACOSX_DEPLOYMENT_TARGET=27.0
  (cd "$repo" && cargo build -p gitdash-bridge --lib --target "$triple" --profile "$profile" \
    --target-dir "$target_dir")
  local built="$target_dir/$triple/${profile/#dev/debug}/libgitdash_bridge.a"
  local lib="$ffi/lib/libgitdash_bridge.a"
  local framework="$ffi/GitDashFFI.xcframework"
  mkdir -p "$ffi/lib" "$ffi/include"
  if [[ -d "$framework" ]] && cmp -s "$built" "$lib" \
    && diff -rq "$client/Generated/include" "$ffi/include" >/dev/null; then
    return 0
  fi
  cp "$built" "$lib"
  rm -rf "$ffi/include" "$framework"
  cp -R "$client/Generated/include" "$ffi/include"
  xcodebuild -create-xcframework -library "$lib" -headers "$ffi/include" -output "$framework" >/dev/null
}

build_engine() {
  say "engine"
  cargo build --release --manifest-path "$repo/core/Cargo.toml" --target-dir "$engine_target_dir"
}

generate_project() {
  command -v xcodegen >/dev/null || { print -u2 "xcodegen is required (brew install xcodegen)"; exit 1; }
  mkdir -p "$mac/.generated"
  (cd "$mac" && xcodegen generate --spec project.yml --quiet)
}

configuration_of() {
  [[ "${1:-debug}" == release ]] && print Release || print Debug
}

app_path() {
  print -r -- "$derived/Build/Products/$(configuration_of "${1:-debug}")/$app_name.app"
}

# SwiftTerm brings a build-tool plugin (its build information), and `xcodebuild` on the command line
# refuses a package plugin nobody has trusted in Xcode; `-skipPackagePluginValidation` trusts it
# here. The package checkouts stay out of the derived data: each is a Git repository, and the
# Builder's cleanup refuses to delete a folder that holds one.
build_xcode() {
  local configuration
  configuration=$(configuration_of "${1:-debug}")
  if [[ "$configuration" == Release ]]; then
    node "$repo/tools/architecture/check.mjs" --release
  fi
  say "app ($configuration)"
  xcodebuild -project "$mac/$app_name.xcodeproj" -scheme "$app_name" -configuration "$configuration" \
    -derivedDataPath "$derived" -clonedSourcePackagesDirPath "$packages" \
    -destination 'platform=macOS,arch=arm64' \
    -skipPackagePluginValidation CODE_SIGNING_ALLOWED=NO ${=GITDASH_XCODEBUILD_ARGS:-} build \
    | grep -E '(error|warning): |\*\* BUILD' | grep -v 'built for newer'
  cp "$repo/LICENSE" "$(app_path "${1:-debug}")/Contents/Resources/LICENSE.txt"
  cp "$repo/THIRD_PARTY_NOTICES.txt" "$(app_path "${1:-debug}")/Contents/Resources/"
  cp "$engine_target_dir/release/gitdash" "$(app_path "${1:-debug}")/Contents/MacOS/gitdash-engine"
}

build_app() {
  build_ffi "${1:-debug}"
  build_engine
  generate_project
  build_xcode "${1:-debug}"
  sign "$(app_path "${1:-debug}")"
  app_path "${1:-debug}"
}

# The identity to sign with: GITDASH_SIGN_IDENTITY when set (`-` signs ad hoc),
# otherwise the one valid code-signing identity in the keychain.
signing_identity() {
  if [[ -n "${GITDASH_SIGN_IDENTITY-}" ]]; then
    print -r -- "$GITDASH_SIGN_IDENTITY"
    return
  fi
  local found
  found=$(security find-identity -v -p codesigning | sed -n 's/^ *[0-9][0-9]*) [0-9A-F]\{40\} "\(.*\)"$/\1/p')
  if [[ $(print -r -- "$found" | grep -c .) -ne 1 ]]; then
    print -u2 "Expected exactly one code-signing identity; set GITDASH_SIGN_IDENTITY (or - for ad hoc)."
    exit 1
  fi
  print -r -- "$found"
}

# macOS files an "Always Allow" on a saved sign-in under the certificate and this identifier.
# Changing either one asks the user again for every account.
sign_engine() {
  local engine="$1" identity="$2"
  codesign --force --options runtime --timestamp=none --sign "$identity" \
    --identifier gitdash-engine "$engine"
}

# Inside out: the engine, then the app around it.
sign() {
  local app="$1" identity
  identity=$(signing_identity)
  say "sign (${identity})"
  sign_engine "$app/Contents/MacOS/gitdash-engine" "$identity"
  codesign --force --options runtime --timestamp=none --sign "$identity" "$app"
}

case "${1:-}" in
  engine) build_engine ;;
  ffi) build_ffi "${2:-debug}" ;;
  project) generate_project ;;
  xcode) build_xcode "${2:-debug}" ;;
  sign) sign "$(app_path "${2:-debug}")" && app_path "${2:-debug}" ;;
  test)
    build_ffi debug
    (cd "$client" && xcrun swift test --scratch-path "$derived/swiftpm")
    ;;
  app) build_app "${2:-debug}" ;;
  *)
    print -u2 "Usage: mac/scripts/build.sh app|test|engine|ffi|project|xcode|sign [debug|release]"
    exit 2
    ;;
esac
