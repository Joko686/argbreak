#!/usr/bin/env bash
# Downloads the argbreak release for this runner and checks it.
set -euo pipefail

if [ -n "$BINARY" ]; then
  echo "path=$BINARY" >>"$GITHUB_OUTPUT"
  exit
fi

case "$RUNNER_OS-$RUNNER_ARCH" in
  Linux-X64) target=x86_64-unknown-linux-musl ;;
  Linux-ARM64) target=aarch64-unknown-linux-musl ;;
  macOS-X64) target=x86_64-apple-darwin ;;
  macOS-ARM64) target=aarch64-apple-darwin ;;
  Windows-*) target=x86_64-pc-windows-msvc ;;
  *)
    echo "::error::argbreak has no release for $RUNNER_OS on $RUNNER_ARCH. Build it and pass its path as 'binary'."
    exit 2
    ;;
esac
repository=${REPOSITORY:-Joko686/argbreak}

# `uses: ...@v0.2.0` installs v0.2.0. A branch or commit has no release.
if [ -z "$VERSION" ] && [[ "$ACTION_REF" =~ ^v[0-9]+\.[0-9]+\.[0-9]+ ]]; then
  VERSION=$ACTION_REF
fi
if [ -z "$VERSION" ]; then
  VERSION=$(gh release view --repo "$repository" --json tagName --jq .tagName)
fi

archive=argbreak-$target.tar.gz
program=argbreak
if [ "$RUNNER_OS" = Windows ]; then
  archive=argbreak-$target.zip
  program=argbreak.exe
fi
dir=$(mktemp -d "${RUNNER_TEMP//\\//}/argbreak.XXXXXX")
cd "$dir"
gh release download "$VERSION" --repo "$repository" --pattern "$archive" --pattern SHA256SUMS
grep -F " $archive" SHA256SUMS >expected
if command -v sha256sum >/dev/null; then sha256sum --check expected; else shasum -a 256 --check expected; fi
if [ "$RUNNER_OS" = Windows ]; then unzip -q "$archive"; else tar -xzf "$archive"; fi
echo "Installed argbreak $VERSION for $target"
echo "path=$dir/$program" >>"$GITHUB_OUTPUT"
