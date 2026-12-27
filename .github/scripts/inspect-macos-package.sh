#!/usr/bin/env bash
# Package the prepared app without signing the outer PKG or running installer hooks.
set -euo pipefail
unset LINKX_PKG_SIGN_ID
mkdir -p ci-out
tools/package-mac-pkg.sh
pkg=linkx-macos-arm64.pkg
expanded="$RUNNER_TEMP/expanded"
pkgutil --expand-full "dist/$pkg" "$expanded"
component="$expanded/LinkX-app.pkg"
app="$component/Payload/LinkX.app"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
test "$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist")" = wang.cai2.linkx
test "$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")" = "$version"
test "$(lipo -archs "$app/Contents/MacOS/LinkX")" = arm64
codesign --verify --strict "$app"
case "$1" in
  adhoc)
    codesign -dvvv "$app" 2>&1 | grep -F 'Signature=adhoc'
    ;;
  signed)
    [[ "$EXPECTED_CERT_SHA256" =~ ^[a-f0-9]{64}$ ]]
    codesign -d --extract-certificates="$RUNNER_TEMP/package-leaf" "$app"
    actual=$(shasum -a 256 "$RUNNER_TEMP/package-leaf0" | cut -d' ' -f1)
    test "$actual" = "$EXPECTED_CERT_SHA256"
    dr=$(codesign -d -r- "$app" 2>/dev/null | sed -n 's/^#* *designated => //p')
    test -n "$dr"
    codesign --verify --strict -R="$dr" dist/LinkX.app
    echo "PASS packaged LinkX $version certificate SHA256 $actual"
    echo "Designated requirement: $dr"
    ;;
  *) exit 2 ;;
esac
cmp dist/LinkX.app/Contents/MacOS/LinkX "$app/Contents/MacOS/LinkX"
cmp LICENSE "$app/Contents/Resources/UULAN-LICENSE.txt"
for script in preinstall postinstall; do
  test -x "$component/Scripts/$script"
  cmp "installer/macos/scripts/$script" "$component/Scripts/$script"
done
cp "dist/$pkg" ci-out/
(cd ci-out && shasum -a 256 "$pkg" >> SHA256SUMS)
