#!/bin/sh
# Puts the built program into an app: package.sh TARGET PLATFORM FOLDER, such as
# package.sh aarch64-apple-ios iPhoneOS out
set -eu
here=$(cd "$(dirname "$0")" && pwd)
app="$3/SkaeraBlank.app"
rm -rf "$app"
mkdir -p "$app"
cp "$here/target/$1/release/skaera-blank" "$app/skaera-blank"
sed "s/PLATFORM/$2/" "$here/Info.plist" > "$app/Info.plist"
plutil -lint "$app/Info.plist"
