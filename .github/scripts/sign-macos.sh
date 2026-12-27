#!/usr/bin/env bash
# Sign only the prepared app. No build, checkout, installation or network calls.
set +x
set -euo pipefail
umask 077
ulimit -c 0
[[ "$GITHUB_ACTIONS" == true && "$RUNNER_ENVIRONMENT" == github-hosted && "$RUNNER_OS" == macOS ]]
[[ "$GITHUB_EVENT_NAME" == workflow_dispatch && "$GITHUB_REF" == refs/heads/main ]]
[[ -d dist/LinkX.app && ! -L dist/LinkX.app ]]
[[ "$EXPECTED_CERT_SHA256" =~ ^[a-f0-9]{64}$ ]]
[[ -n "$P12_BASE64" && -n "$P12_PASSWORD" ]] || { echo 'Missing signing secrets' >&2; exit 1; }

# Do not pass signing secrets to child processes through their environment.
export -n P12_BASE64 P12_PASSWORD
ssl="$(brew --prefix openssl@3)/bin/openssl"
previous=()
while IFS= read -r entry; do
  [[ -z "$entry" ]] || previous+=("$entry")
done < <(security list-keychains -d user | sed -E 's/^[[:space:]]*"//;s/"$//')
test "${#previous[@]}" -gt 0
scratch=$(mktemp -d "$RUNNER_TEMP/linkx-key.XXXXXXXX")
kc="$scratch/signing.keychain-db"
cleanup() {
  local status=$?
  trap - EXIT
  set +e
  unset P12_BASE64 P12_PASSWORD kp
  security list-keychains -d user -s "${previous[@]}" || status=1
  if [[ -f "$kc" ]]; then security delete-keychain "$kc" || status=1; fi
  rm -rf "$scratch" || status=1
  local current
  current=$(security list-keychains -d user) || status=1
  if [[ -e "$scratch" || "$current" == *"$kc"* ]]; then
    status=1
  elif [[ $status == 0 ]]; then
    echo 'PASS signing keychain and temporary files removed'
  fi
  exit "$status"
}
trap cleanup EXIT

printf '%s' "$P12_BASE64" | base64 --decode > "$scratch/app.p12"
unset P12_BASE64
# Read PBES2 archives with OpenSSL and check the leaf before importing the key.
p12=(pkcs12 -in "$scratch/app.p12" -passin stdin)
"$ssl" "${p12[@]}" -noout <<< "$P12_PASSWORD"
"$ssl" "${p12[@]}" -nokeys -clcerts <<< "$P12_PASSWORD" |
  "$ssl" x509 -outform der -out "$scratch/leaf.der"
actual=$(shasum -a 256 "$scratch/leaf.der" | cut -d' ' -f1)
[[ "$actual" == "$EXPECTED_CERT_SHA256" ]] || { echo 'Unexpected signing certificate' >&2; exit 1; }
cert=(x509 -inform der -in "$scratch/leaf.der" -noout)
"$ssl" "${cert[@]}" -checkend 0
if ! "$ssl" "${cert[@]}" -checkend 15552000; then
  echo '::warning::Signing certificate expires within 180 days'
fi
# codesign selects by SHA-1; certificate pinning uses SHA-256 before and after signing.
identity=$("$ssl" "${cert[@]}" -sha1 -fingerprint | cut -d= -f2 | tr -d :)
[[ "$identity" =~ ^[[:xdigit:]]{40}$ ]]
kp=$("$ssl" rand -hex 32)
echo "::add-mask::$kp"
security create-keychain -p "$kp" "$kc"
security list-keychains -d user -s "$kc" "${previous[@]}"
security set-keychain-settings -lut 600 "$kc"
security unlock-keychain -p "$kp" "$kc"
security import "$scratch/leaf.der" -k "$kc" -t cert
"$ssl" "${p12[@]}" -nocerts -noenc <<< "$P12_PASSWORD" |
  "$ssl" rsa -traditional -out "$scratch/key.pem"
unset P12_PASSWORD
rm "$scratch/app.p12"
security import "$scratch/key.pem" -k "$kc" -t priv -f openssl -x -T /usr/bin/codesign
rm "$scratch/key.pem"
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$kp" "$kc" >/dev/null
unset kp
security find-identity -p codesigning "$kc" | grep -F "$identity" >/dev/null
codesign --force --sign "$identity" --keychain "$kc" --timestamp=none dist/LinkX.app
codesign --verify --strict dist/LinkX.app
codesign -d --extract-certificates="$scratch/signed" dist/LinkX.app
cmp "$scratch/leaf.der" "$scratch/signed0"
echo "PASS certificate SHA256 $actual"
