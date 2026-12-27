#!/bin/zsh
# Self-test on this Mac alone (no second computer): LinkX's own host and viewer against each other
# over 127.0.0.1 — `LinkX --selftest`, host/Sources/UulanMac/SelfTest.swift. Runs dist/LinkX.app's
# binary, which uses the app's Screen Recording permission; the running app, its host (port 47800)
# and host.log are left alone. Report on stdout, details in ~/Library/Logs/LinkX/selftest.log.
#   tools/selftest-mac.sh [SECONDS]     SECONDS of streaming in the middle (default 5)
# Exit code: 0 passed, 1 a check failed, 2 couldn't run.
set -u
DIR=${0:A:h:h}
app=${LINKX_APP:-$DIR/dist/LinkX.app}
[[ -x $app/Contents/MacOS/LinkX ]] || { echo "no $app - run tools/package-mac.sh first"; exit 2; }
exec "$app/Contents/MacOS/LinkX" --selftest "${1:-5}"
