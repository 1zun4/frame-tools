#!/usr/bin/env bash
set -euo pipefail

source=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git -c advice.detachedHead=false clone -q --depth 1 -b v3.2.1 https://github.com/facebook/yoga "$work/yoga"
cp "$source/bindings.cpp" "$work/"
podman run --rm -v "$work:/w:Z" -w /w docker.io/mstorsjo/llvm-mingw:20261202 sh -euc '
  aarch64-w64-mingw32-clang++ -std=c++20 -O2 -D_WINDLL -DNDEBUG -Iyoga \
    $(find yoga/yoga -name "*.cpp") bindings.cpp -shared -static -s -o yoga.dll
'
cp "$work/yoga.dll" "$1"
