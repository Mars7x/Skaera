#!/bin/sh
# Puts a built example into an app: package.sh EXAMPLE TARGET PLATFORM FOLDER,
# such as package.sh hello aarch64-apple-ios iPhoneOS out
set -eu
here=$(cd "$(dirname "$0")" && pwd)
app="$4/$1.app"
rm -rf "$app"
mkdir -p "$app"
cp "$here/../../target/$2/release/examples/$1" "$app/$1"
strip -x "$app/$1"
# An app's id has no underscores.
id=$(echo "$1" | tr _ -)
sed "s/PLATFORM/$3/; s/Skaera.EXAMPLE/Skaera.$id/; s/EXAMPLE/$1/" "$here/Info.plist" > "$app/Info.plist"
plutil -lint "$app/Info.plist"
