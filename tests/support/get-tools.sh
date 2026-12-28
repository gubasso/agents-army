#!/usr/bin/env bash
# Fill target/test-packages/ once with the wheels of tools.txt, and link the
# Python that they fit. The tests then use this folder and no network.
set -euo pipefail

python=3.14.11
pip=26.3.1
here=$(dirname "$0")
folder=target/test-packages
stamp=$folder/$(cat "$here/tools.txt" "$0" | sha256sum | cut -c 1-16)
if [ -e "$stamp" ] && [ -x "$folder/python" ]; then
    exit 0
fi
rm -rf "$folder"
mkdir -p "$folder/wheels"
# A lock file of `uv` names the packages of every platform, so the folder holds
# the ones of the other platforms too.
sed 's/ ; [^\\]*\\$/ \\/' "$here/tools.txt" > "$folder/every-platform.txt"
uvx "pip@$pip" download --quiet --no-deps --only-binary :all: --python-version "$python" \
    --require-hashes --requirement "$folder/every-platform.txt" --dest "$folder/wheels"
uv python install --quiet "$python"
ln -s "$(uv python find "$python")" "$folder/python"
touch "$stamp"
