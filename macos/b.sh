#!/bin/sh
# Builds and shows only what is wrong: file, line, message.
cd "$(dirname "$0")" || exit 1
swift build "$@" 2>&1 | sed $'s/\x1b\\[[0-9;]*m//g' | grep -E '^/.*(error|warning):|^error|Compiling|Build complete' | grep -v VisionaireCore.swift | sed -e "s|$PWD/Sources/||" -e 's/ \[#.*//' -e '/^error: SwiftCompile/d' | sort -u | head -${LINES_MAX:-60}
