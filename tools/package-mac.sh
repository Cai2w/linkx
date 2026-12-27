#!/bin/zsh
# Builds the Mac app and packages it as dist/LinkX.app (signed), plus the bare binary
# dist/LinkX for running from Terminal.
#   tools/package-mac.sh              build (release), package, sign
#   tools/package-mac.sh --no-build   package what target/release already has
#   tools/package-mac.sh --intel      for Intel Macs, as dist/intel/LinkX.app (also with --no-build).
#                                     Needs `rustup target add x86_64-apple-darwin`.
#
# Use a dedicated LinkX identity for stable upgrades.
# Signing, the first that is there:
#   $LINKX_SIGN_ID (identity name or SHA-1; CI sets it after importing the secret)
#   $LINKX_SIGN_P12, by default local/signing/LinkX-signing.p12 (the same certificate; password
#     in p12-password next to it), imported into a keychain of its own under target/ (not the
#     login keychain, and not added to the keychain search list)
#   the first "Apple Development" or "Developer ID Application" identity in the keychain
#   ad-hoc: changes with every build, so the app has to be allowed again after each one
set -eu
ROOT=${0:A:h:h}
zparseopts -D -F -- -no-build=no_build -intel=intel || exit 2
DIST=$ROOT/dist${intel:+/intel}
BIN=$ROOT/target/${intel:+x86_64-apple-darwin/}release/linkx
APP=$DIST/LinkX.app
cd $ROOT

if [[ -z $no_build ]]; then
  export MACOSX_DEPLOYMENT_TARGET=14.0
  if [[ -n $intel ]]; then
    cargo build --locked --release -p linkx --target x86_64-apple-darwin
  else
    cargo build --locked --release -p linkx
  fi
fi
[[ -x $BIN ]] || { echo "no $BIN: build first"; exit 1; }

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
build=$(TZ=Asia/Shanghai date +%Y%m%d%H%M)

tmp=$DIST/.LinkX.app.tmp
rm -rf $tmp
mkdir -p $tmp/Contents/MacOS $tmp/Contents/Resources
cp $BIN $tmp/Contents/MacOS/LinkX
cp client/macos/AppIcon.icns $tmp/Contents/Resources/
cp LICENSE $tmp/Contents/Resources/UULAN-LICENSE.txt
sed -e "s/@VERSION@/$version/" -e "s/@BUILD@/$build/" client/macos/Info.plist > $tmp/Contents/Info.plist
printf 'APPL????' > $tmp/Contents/PkgInfo

id=${LINKX_SIGN_ID:-}
kc_args=()
p12=${LINKX_SIGN_P12:-$ROOT/local/signing/LinkX-signing.p12}
if [[ -z $id && -f $p12 ]]; then
  kc=$ROOT/target/LinkX-signing.keychain-db
  kpw_file=$ROOT/target/LinkX-signing.keychain-pw
  if [[ ! -f $kc || ! -f $kpw_file || $p12 -nt $kc ]]; then
    search=("${(@f)$(security list-keychains -d user | tr -d ' "')}")
    rm -f $kc
    mkdir -p ${kc:h}
    (umask 077; openssl rand -hex 16 > $kpw_file)
    security create-keychain -p "$(<$kpw_file)" $kc
    security list-keychains -d user -s $search  # keep it out of the search list
    security set-keychain-settings $kc          # no auto-lock
    security unlock-keychain -p "$(<$kpw_file)" $kc
    security import $p12 -k $kc -P "$(<${p12:h}/p12-password)" -T /usr/bin/codesign >/dev/null
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$(<$kpw_file)" $kc >/dev/null
  fi
  security unlock-keychain -p "$(<$kpw_file)" $kc
  id=$(security find-identity -p codesigning $kc | awk '/"LinkX Release Signing"/ {print $2; exit}')
  [[ -n $id ]] || { echo "no \"LinkX Release Signing\" identity in $p12"; exit 1; }
  kc_args=(--keychain $kc)
fi
if [[ -z $id ]]; then
  id=$(security find-identity -v -p codesigning | awk '/"(Apple Development|Developer ID Application):/ {print $2; exit}')
fi
if [[ -n $id ]]; then
  codesign --force --sign "$id" $kc_args --timestamp=none $tmp
  how="signed ($(codesign -dvv $tmp 2>&1 | sed -n 's/^Authority=\([^:]*\).*/\1/p' | head -1))"
else
  codesign --force --sign - $tmp
  how="ad-hoc signed: Screen Recording / Accessibility must be allowed again after each update"
fi
codesign --verify --strict $tmp

# Swap in. For a running app macOS checks Screen Recording against its executable, which must
# still exist, and the bundle at the path it was launched from, which must carry the same
# signature identity. Delete the old bundle and the running LinkX fails every capture until it
# is restarted; rename it and put the new one in its place and it keeps working. So a bundle
# LinkX still runs from is kept as dist/.LinkX.app.old-* and removed by a later run once unused.
pids_of() { lsof -t $1/Contents/MacOS/LinkX 2>/dev/null | tr '\n' ' ' }
for stale in $DIST/.LinkX.app.old-*(N) $APP.old(N); do
  if [[ -z $(pids_of $stale) ]]; then rm -rf $stale; fi
done
running=
if [[ -e $APP ]]; then
  running=$(pids_of $APP)
  prev=$DIST/.LinkX.app.old-$(date +%s)
  mv $APP $prev
  mv $tmp $APP
  if [[ -z $running ]]; then rm -rf $prev; fi
else
  mv $tmp $APP
fi
cp $BIN $DIST/.LinkX.tmp && mv -f $DIST/.LinkX.tmp $DIST/LinkX
echo "${APP#$ROOT/} $version ($build), wang.cai2.linkx, $how"
if [[ -n $running ]]; then
  echo "LinkX (pid ${running% }) still runs the previous build: quit and reopen it to use this one"
fi
