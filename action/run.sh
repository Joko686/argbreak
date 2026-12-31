#!/usr/bin/env bash
# Compares both versions, writes the job summary and comments on the pull request.
set -euo pipefail
# Git Bash on Windows would rewrite a command line such as `python D:/tool.py`.
export MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*'

work=$(mktemp -d "${RUNNER_TEMP//\\//}/argbreak.XXXXXX")
read -ra crawl <<<"$CRAWL_OPTIONS"

# Each program is read once. The reports below work on the snapshots.
snapshot() {
  if [[ "$1" == *.json ]]; then
    cp -- "$1" "$2"
  else
    "$ARGBREAK" snapshot "$1" --output "$2" ${crawl[@]+"${crawl[@]}"}
  fi
}
snapshot "$OLD" "$work/old.json"
snapshot "$NEW" "$work/new.json"

command=diff
rest=()
while IFS= read -r path; do
  path=${path%$'\r'}
  if [ -n "$path" ]; then
    command=scan
    rest+=("$path")
  fi
done <<<"$SCRIPTS"
options=()
if [ -n "$NAME" ] && [ "$command" = scan ]; then options+=("--name=$NAME"); fi
if [ -n "$OLD_VERSION" ]; then options+=("--old-version=$OLD_VERSION"); fi
if [ -n "$NEW_VERSION" ]; then options+=("--new-version=$NEW_VERSION"); fi

compare() {
  "$ARGBREAK" "$command" ${options[@]+"${options[@]}"} "$@" -- \
    "$work/old.json" "$work/new.json" ${rest[@]+"${rest[@]}"}
}
compare --json --fail-on never >"$work/report.json"
compare --format markdown --fail-on never >"$work/report.md"
status=0
compare --fail-on "$FAIL_ON" || status=$?

count() { jq --arg severity "$1" '[.findings[] | select(.severity == $severity)] | length' "$work/report.json" | tr -d '\r'; }
{
  echo "breaking=$(count breaking)"
  echo "risky=$(count risky)"
  echo "bump=$(jq -r .semver.suggested "$work/report.json" | tr -d '\r')"
  echo "report=$work/report.md"
} >>"$GITHUB_OUTPUT"
cat "$work/report.md" >>"$GITHUB_STEP_SUMMARY"

comment() {
  local comments="repos/$GITHUB_REPOSITORY/issues/$PULL_REQUEST/comments" id all
  # An older comment is updated, so that a pull request has only one.
  all=$(gh api --paginate "$comments" --jq '.[] | select(.user.type == "Bot" and (.body | startswith("<!-- argbreak -->"))) | .id') || return
  id=${all%%$'\n'*}
  if [ -n "$id" ]; then
    gh api --silent --method PATCH "repos/$GITHUB_REPOSITORY/issues/comments/$id" --field "body=@$work/report.md"
  elif [ "$COMMENT" = always ] || [ "$(jq '.findings | length' "$work/report.json" | tr -d '\r')" != 0 ]; then
    gh api --silent --method POST "$comments" --field "body=@$work/report.md"
  fi
}
if [ "$COMMENT" != never ] && [ -n "$PULL_REQUEST" ]; then
  # The token of a pull request from a fork may not write.
  comment || echo "::warning::argbreak could not comment on the pull request. It needs 'permissions: pull-requests: write'. The report is in the job summary."
fi
exit "$status"
