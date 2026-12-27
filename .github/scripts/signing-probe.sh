#!/usr/bin/env bash
# Run only on the hosted runner. Never import an existing identity or publish packages.
set -euo pipefail
set +x
umask 077
[[ "$GITHUB_ACTIONS" == true && "$RUNNER_ENVIRONMENT" == github-hosted && "$RUNNER_OS" == macOS ]]
ssl="$(brew --prefix openssl@3)/bin/openssl"
scratch=$(mktemp -d "$RUNNER_TEMP/linkx-sign.XXXXXXXX")
kc="$scratch/probe.keychain-db"
original=()
while IFS= read -r entry; do
  [[ -z "$entry" ]] || original+=("$entry")
done < <(security list-keychains -d user | sed -E 's/^[[:space:]]*"//;s/"$//')
test "${#original[@]}" -gt 0
cleanup() {
  local status=$?
  trap - EXIT
  set +e
  security list-keychains -d user -s "${original[@]}" || status=1
  if [[ -f "$kc" ]]; then security delete-keychain "$kc" || status=1; fi
  rm -rf "$scratch" || status=1
  if [[ -e "$scratch" ]] || security list-keychains -d user | grep -Fq "$kc"; then
    status=1
  else
    echo 'Temporary signing files and keychain removed'
  fi
  exit "$status"
}
trap cleanup EXIT
trap 'echo "Signing check failed at line $LINENO" >&2' ERR

# Use the same certificate profile for both versions; generate all material here.
pw=$("$ssl" rand -hex 32)
kp=$("$ssl" rand -hex 32)
echo "::add-mask::$pw"
echo "::add-mask::$kp"
cn="LinkX Disposable Probe $GITHUB_RUN_ID-$GITHUB_RUN_ATTEMPT"
"$ssl" req -config /dev/null -new -x509 -newkey rsa:3072 -sha256 -days 1 -noenc \
  -subj "/CN=$cn" -addext 'basicConstraints=critical,CA:FALSE' \
  -addext 'keyUsage=critical,digitalSignature' -addext 'extendedKeyUsage=critical,codeSigning' \
  -keyout "$scratch/key.pem" -out "$scratch/cert.pem" 2>/dev/null
"$ssl" pkcs12 -export -inkey "$scratch/key.pem" -in "$scratch/cert.pem" \
  -name "$cn" -iter 200000 -keypbe AES-256-CBC -certpbe AES-256-CBC -macalg SHA256 \
  -passout stdin -out "$scratch/probe.p12" <<< "$pw"
"$ssl" x509 -in "$scratch/cert.pem" -outform der -out "$scratch/cert.der"
identity=$("$ssl" x509 -in "$scratch/cert.pem" -noout -sha1 -fingerprint | cut -d= -f2 | tr -d :)
[[ "$identity" =~ ^[[:xdigit:]]{40}$ ]]
security create-keychain -p "$kp" "$kc"
security list-keychains -d user -s "$kc" "${original[@]}"
security set-keychain-settings -lut 1800 "$kc"
security unlock-keychain -p "$kp" "$kc"
# Validate the encrypted archive using its producer. Some macOS importers
# reject PBES2 / SHA-256 PKCS#12 archives even with the correct password.
rm "$scratch/key.pem"
p12=(pkcs12 -in "$scratch/probe.p12" -passin stdin)
"$ssl" "${p12[@]}" -noout <<< "$pw"
"$ssl" "${p12[@]}" -nokeys <<< "$pw" |
  "$ssl" x509 -outform der -out "$scratch/import.der"
cmp "$scratch/cert.der" "$scratch/import.der"
"$ssl" "${p12[@]}" -nocerts -noenc <<< "$pw" |
  "$ssl" rsa -traditional -out "$scratch/key.pem"
security import "$scratch/import.der" -k "$kc" -t cert
security import "$scratch/key.pem" -k "$kc" -t priv -f openssl -T /usr/bin/codesign
echo 'PASS PKCS12 integrity and certificate round-trip'
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$kp" "$kc" >/dev/null
unset pw kp
rm -f "$scratch/probe.p12" "$scratch/key.pem"
security find-identity -p codesigning "$kc" | grep -F "$identity" >/dev/null
if [[ ${1:-} == --preflight ]]; then
  echo 'int main(void) { return 0; }' | xcrun clang -x c - -o "$scratch/sample"
  codesign --force --sign "$identity" --timestamp=none "$scratch/sample"
  codesign --verify --strict "$scratch/sample"
  codesign -d --extract-certificates="$scratch/leaf" "$scratch/sample"
  cmp "$scratch/cert.der" "$scratch/leaf0"
  echo 'PASS disposable codesign preflight'
  exit 0
fi
echo "Disposable certificate SHA256 $(shasum -a 256 "$scratch/cert.der" | cut -d' ' -f1)"

# Compare the same designated requirement strings as the install hooks, without running them.
requirement() {
  codesign -d -r- "$1" 2>/dev/null | sed -n 's/^#* *designated => //p'
}
export LINKX_SIGN_ID="$identity"
unset LINKX_PKG_SIGN_ID LINKX_SIGN_P12
for variant in current next; do
  cd "$RUNNER_TEMP/$variant"
  version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
  echo "Signing LinkX $version"
  tools/package-mac.sh --no-build
  tools/package-mac-pkg.sh
  pkg=dist/linkx-macos-arm64.pkg
  expanded="$RUNNER_TEMP/$variant-expanded"
  pkgutil --expand-full "$pkg" "$expanded"
  component="$expanded/LinkX-app.pkg"
  app="$component/Payload/LinkX.app"
  for hook in preinstall postinstall; do
    cmp "installer/macos/scripts/$hook" "$component/Scripts/$hook"
  done
  test "$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist")" = wang.cai2.linkx
  test "$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")" = "$version"
  test "$(lipo -archs "$app/Contents/MacOS/LinkX")" = arm64
  cmp dist/LinkX.app/Contents/MacOS/LinkX "$app/Contents/MacOS/LinkX"
  codesign --verify --strict --verbose=2 "$app"
  codesign -d --extract-certificates="$scratch/$variant-leaf" "$app"
  cmp "$scratch/cert.der" "$scratch/${variant}-leaf0"
  dr=$(requirement "$app")
  test -n "$dr"
  test "$dr" = "$(requirement dist/LinkX.app)"
  printf '%s\n' "$dr" > "$scratch/$variant.dr"
  cdhash=$(codesign -dvvv "$app" 2>&1 | sed -n 's/^CDHash=//p')
  test -n "$cdhash"
  echo "$cdhash" > "$scratch/$variant.cdhash"
  echo "PASS version=$version CDHash=$cdhash PKG_SHA256=$(shasum -a 256 "$pkg" | cut -d' ' -f1)"
done
cmp "$scratch/current.dr" "$scratch/next.dr"
test "$(cat "$scratch/current.cdhash")" != "$(cat "$scratch/next.cdhash")"
for variant in current next; do
  codesign --verify --strict -R="$(cat "$scratch/current.dr")" \
    "$RUNNER_TEMP/$variant-expanded/LinkX-app.pkg/Payload/LinkX.app"
done
echo "PASS distinct code, same signer and designated requirement: $(cat "$scratch/current.dr")"
