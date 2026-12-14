#!/bin/bash
# Builds the release binary in Docker and puts it, its checksum and release notes in dist/, ready for:
#   gh release create v$VERSION --title "Bedrock Downloader $VERSION" dist/bedrock-downloader-x86_64 dist/bedrock-downloader-x86_64.sha256 --notes-file dist/NOTES.md
# The asset names stay the same in every release: self-update and releases/latest/download/... rely on them.
# Refuses uncommitted changes, so a release is always a commit's build.
set -euo pipefail
REPO="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
ASSET=bedrock-downloader-x86_64
# 0.4.1 and older update from the asset's name before the rename: releases carry a copy under it (OLD_ASSET_NAME=0 to stop)
OLD_ASSET=bedrock-uwp-downloader-x86_64
OLD_ASSET_NAME="${OLD_ASSET_NAME:-1}"
[ -z "$(git status --porcelain)" ] || { echo "error: commit your changes first" >&2; exit 1; }
scripts/build.sh test --release
scripts/build.sh
BIN=target/x86_64-unknown-linux-gnu/release/bedrock-downloader
"$BIN" --version | grep -qx "bedrock-downloader $VERSION" || { echo "error: the binary doesn't report $VERSION" >&2; exit 1; }
mkdir -p dist
cp "$BIN" "dist/$ASSET"
(cd dist && sha256sum "$ASSET" > "$ASSET.sha256")
old=""
if [ "$OLD_ASSET_NAME" = 1 ]; then
    cp "dist/$ASSET" "dist/$OLD_ASSET"
    (cd dist && sha256sum "$OLD_ASSET" > "$OLD_ASSET.sha256")
    old=" dist/$OLD_ASSET dist/$OLD_ASSET.sha256"
fi
glibc="$(objdump -T "dist/$ASSET" | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1)"
cat > dist/NOTES.md <<EOT
Bedrock Downloader $VERSION, built from $(git rev-parse --short HEAD).

Download \`$ASSET\`, make it executable and run it:

\`\`\`bash
chmod +x $ASSET && ./$ASSET
\`\`\`

x86-64 Linux with glibc ${glibc#GLIBC_} or newer.
EOT
echo "dist/ is ready for v$VERSION:"
ls -l dist
echo "gh release create v$VERSION --title \"Bedrock Downloader $VERSION\" dist/$ASSET dist/$ASSET.sha256$old --notes-file dist/NOTES.md"
