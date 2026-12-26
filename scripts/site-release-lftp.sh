#!/usr/bin/env bash
# Prints the lftp commands that publish the built landing without mixing two
# releases (#155). Every file is first uploaded to a staging folder inside the
# site, then renamed into place: assets first, pages after them, version.json
# last. A rename swaps a whole file, so no visitor reads a half written one.
# Usage: site-release-lftp.sh <dist-dir> <remote-dir> <published-pages-dir>
set -euo pipefail
export LC_ALL=C

DIST="${1:?dist directory}"
TARGET="${2:?remote directory}"
PUBLISHED="${3:?directory holding the pages that are online now}"
STAGING="${TARGET}/.capink-staging"

if [ ! -f "${DIST}/index.html" ]; then
  echo "ERROR: ${DIST}/index.html is missing; refusing to publish" >&2
  exit 1
fi
FILES="$(cd "$DIST" && find . -type f | sed 's|^\./||' | sort)"
# The names end up inside an lftp command line.
if grep -Evq '^[A-Za-z0-9._/-]+$' <<< "$FILES"; then
  echo "ERROR: unexpected characters in a file name under ${DIST}" >&2
  exit 1
fi
ORDERED="$(awk '{ rank = 1 }
  /^_astro\// { rank = 0 }
  $0 == ".htaccess" { rank = 2 }
  /\.html$/ { rank = 3 }
  $0 == "index.html" { rank = 4 }
  $0 == "version.json" { rank = 5 }
  { print rank "\t" $0 }' <<< "$FILES" | sort -s -n -k1,1 | cut -f2-)"

# fail-exit is off only where the command fails because there is nothing to do:
# no staging folder left over, or a folder that already exists.
printf 'set cmd:fail-exit false;\nrm -r -f "%s";\nset cmd:fail-exit true;\n' "$STAGING"
printf 'mirror --reverse --verbose --parallel=4 "%s" "%s";\n' "$DIST" "$STAGING"
printf 'set cmd:fail-exit false;\n'
(cd "$DIST" && find . -mindepth 1 -type d | sed 's|^\./||' | sort) | while IFS= read -r dir; do
  printf 'mkdir -p -f "%s/%s";\n' "$TARGET" "$dir"
done
printf 'set cmd:fail-exit true;\n'
while IFS= read -r file; do
  printf 'mv "%s/%s" "%s/%s";\n' "$STAGING" "$file" "$TARGET" "$file"
done <<< "$ORDERED"
printf 'rm -r -f "%s";\n' "$STAGING"

# Last, remove what this release no longer ships. --only-missing uploads nothing
# that was just renamed into place. The assets named by the pages that were
# online stay until the next deploy, for visitors who already hold those pages.
printf 'mirror --reverse --delete --only-missing --verbose'
printf ' --exclude-glob %s' '.well-known/' '.well-known/**' 'cgi-bin/' '.htaccess'
{ cat "$PUBLISHED"/*.html 2>/dev/null || true; } \
  | { grep -oE '/_astro/[A-Za-z0-9._-]+' || true; } | sort -u \
  | while IFS= read -r asset; do printf ' --exclude-glob %s' "${asset#/}"; done
printf ' "%s" "%s";\n' "$DIST" "$TARGET"
