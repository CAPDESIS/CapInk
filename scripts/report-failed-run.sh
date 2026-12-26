#!/usr/bin/env bash
# Opens one issue per failing workflow, or comments on the one already open (#148).
# Reads the finished run from RUN_* variables set by notify-failure.yml.
set -euo pipefail

: "${GITHUB_REPOSITORY:?}" "${RUN_ID:?}" "${RUN_NAME:?}" "${RUN_URL:?}" "${RUN_SHA:?}"
: "${RUN_BRANCH:?}" "${RUN_EVENT:?}" "${RUN_CONCLUSION:?}" "${RUN_REPOSITORY:?}"

# Pull request results are already shown to their author, and a fork must not be
# able to open issues here by failing its own run.
if [[ "$RUN_EVENT" == pull_request* || "$RUN_REPOSITORY" != "$GITHUB_REPOSITORY" ]]; then
  echo "Run ${RUN_ID} comes from a pull request or a fork; nothing to report."
  exit 0
fi

case "$RUN_CONCLUSION" in
  failure | timed_out | startup_failure) ;;
  cancelled)
    # A job stopped half way (a time limit, for example) is a failure. A run
    # replaced while still waiting never ran a step.
    STOPPED="$(gh api "repos/${GITHUB_REPOSITORY}/actions/runs/${RUN_ID}/jobs" \
      | jq '[.jobs[] | select(.conclusion == "cancelled" and (.steps | length) > 0)] | length')"
    if [ "$STOPPED" -eq 0 ]; then
      echo "Run ${RUN_ID} was cancelled before any job started; nothing to report."
      exit 0
    fi
    ;;
  *)
    echo "Run ${RUN_ID} ended in ${RUN_CONCLUSION}; nothing to report."
    exit 0
    ;;
esac

TITLE="CI failure: ${RUN_NAME}"
BODY="\`${RUN_NAME}\` ended in \`${RUN_CONCLUSION}\` on \`${RUN_BRANCH}\` at \`${RUN_SHA}\` (${RUN_EVENT}).

${RUN_URL}"

# Only labelled issues count, and only a collaborator can set a label, so a
# look-alike title opened by someone else cannot absorb the report.
gh label create ci-failure --repo "$GITHUB_REPOSITORY" --color B60205 \
  --description "A workflow run failed after merge" --force
EXISTING="$(gh api "repos/${GITHUB_REPOSITORY}/issues?state=open&labels=ci-failure&per_page=100" \
  | jq -r --arg title "$TITLE" 'map(select(.title == $title and .pull_request == null)) | .[0].number // empty')"

if [ -n "$EXISTING" ]; then
  gh issue comment "$EXISTING" --repo "$GITHUB_REPOSITORY" --body "$BODY"
else
  gh issue create --repo "$GITHUB_REPOSITORY" --title "$TITLE" --label ci-failure --body "$BODY"
fi
