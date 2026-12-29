#!/bin/sh
# SPDX-License-Identifier: FSL-1.1-ALv2
set -eu

mise_version=$(awk -F '"' '/^rust = / {print $2}' mise.toml)
image=$(awk '$1 == "FROM" && $4 == "builder" {print $2}' Dockerfile)
case "$image" in
    rust:"$mise_version"-*@sha256:*) ;;
    *) echo "Rust mismatch: mise.toml pins $mise_version, Dockerfile uses $image" >&2; exit 1 ;;
esac

compiler=$(docker run --rm "$image" rustc --version)
if [ "$(echo "$compiler" | awk '{print $2}')" != "$mise_version" ]; then
    echo "Rust mismatch: mise.toml pins $mise_version, $image reports $compiler" >&2
    exit 1
fi
