#!/bin/sh
# Build Private AI and pack it into one .krate with its model inside.
#
#   tools/pack.sh MODEL_DIR OUT.krate [KRATE_BIN]
#
# MODEL_DIR is the Hugging Face checkout of Qwen/Qwen3-0.6B (config.json,
# tokenizer.json, model.safetensors). The model parts are made into assets/
# (8-bit, 636,596,884 bytes in 13 parts), the app is built, and the bundle is
# packed WITHOUT source/: with its source a bundle carrying over 256 MB of
# assets is refused on open (BUGS.md K-1394). Drop the staging step once
# that is fixed.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
model=$1
out=$2
krate=${3:-krate}
python3 -I "$here/tools/convert.py" "$model" "$here/assets" --bits 8
(cd "$here" && cargo component build --release)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cp "$here/manifest.toml" "$stage/manifest.toml"
ln -s "$here/assets" "$stage/assets"
"$krate" pack "$here/target/wasm32-wasip1/release/krate_private_ai.wasm" \
  --manifest "$stage/manifest.toml" -o "$out"
