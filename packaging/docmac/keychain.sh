#!/bin/sh
# Put the signing certificate in a keychain of its own and print the name codesign knows it by. For GitHub Actions.
# keychain.sh FILE.p12 FILE-WITH-THE-PASSWORD
set -eu
umask 077
box="$(mktemp -d)/docmac.keychain-db"
lock="$(openssl rand -hex 24)"
{
  security create-keychain -p "$lock" "$box"
  security set-keychain-settings -lut 7200 "$box"
  security unlock-keychain -p "$lock" "$box"
  security import "$1" -k "$box" -P "$(cat "$2")" -T /usr/bin/codesign
  security set-key-partition-list -S apple-tool:,apple: -s -k "$lock" "$box" > /dev/null
  # shellcheck disable=SC2046
  security list-keychains -d user -s "$box" $(security list-keychains -d user | tr -d '"')
} >&2
security find-certificate -Z "$box" | awk '/^SHA-1 hash:/ { print $3; exit }'
