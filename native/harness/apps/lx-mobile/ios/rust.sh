#!/bin/sh
# Builds the player as a library for what Xcode is about to build. Xcode runs this by itself.
# LX_IOS_LIBS names a folder with <iphoneos|iphonesimulator>/liblxmobile.a that is there already.
set -e
cd "$(dirname "$0")/../../.."
out="${BUILT_PRODUCTS_DIR:?only from Xcode}"
if [ -n "$LX_IOS_LIBS" ]; then
  exec cp "$LX_IOS_LIBS/$PLATFORM_NAME/liblxmobile.a" "$out/"
fi
PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
command -v cargo >/dev/null || { echo "error: 请先安装 Rust：https://rustup.rs"; exit 1; }
[ "$PLATFORM_NAME" = iphonesimulator ] && target=aarch64-apple-ios-sim || target=aarch64-apple-ios
command -v rustup >/dev/null && rustup target add "$target"
[ "$CONFIGURATION" = Debug ] || release=--release
# Xcode points the compiler at the phone, but build scripts run on the Mac.
sdk="$SDKROOT"; unset SDKROOT
env -u LIBRARY_PATH IPHONEOS_DEPLOYMENT_TARGET="$IPHONEOS_DEPLOYMENT_TARGET" cargo rustc --locked -p lx-mobile --crate-type staticlib --target "$target" $release
[ -n "$release" ] && kind=release || kind=debug
cp "${CARGO_TARGET_DIR:-target}/$target/$kind/liblxmobile.a" "$out/"
