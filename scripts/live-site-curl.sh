#!/usr/bin/env bash
# Read-only landing probes. Limit retries to transient curl errors (including
# 429 and 503). Preserve the caller's status, redirect and content checks.
set -euo pipefail
exec curl --retry 2 --retry-max-time 45 --max-time 20 "$@"
