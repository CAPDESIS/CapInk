#!/usr/bin/env bash
set -euo pipefail

bin="target/${TARGET}/release/capink${EXT}"
dir="out/${LABEL}"
mkdir -p "$dir"
case "$ROSETTA" in
  true) arch -x86_64 "$bin" --smoke --bench --json ;;
  false) "$bin" --smoke --bench --json ;;
  *) echo "Invalid Rosetta setting" >&2; exit 1 ;;
esac | tee "$dir/bench.json"
node .github/actions/ci-build/check-report.mjs "$dir/bench.json"
cp "$bin" "$dir/$ASSET"
cd "$dir"
size=$(wc -c < "$ASSET" | tr -d '[:space:]')
if [ "$size" -eq 0 ] || [ "$size" -ge 2621440 ]; then
  echo "Invalid binary size of $size bytes (expected 1 to 2621439)" >&2
  exit 1
fi
if command -v sha256sum >/dev/null 2>&1; then
  sha256sum "$ASSET" > "$ASSET.sha256"
else
  shasum -a 256 "$ASSET" > "$ASSET.sha256"
fi
{
  echo "## Target: ${LABEL} (\`${TARGET}\`)"
  echo "- Binary size: ${size} bytes (< 2,621,440 bytes limit)"
  echo "- SHA-256: \`$(cut -d' ' -f1 "$ASSET.sha256")\`"
  echo '```json'
  cat bench.json
  echo '```'
} >> "$GITHUB_STEP_SUMMARY"
