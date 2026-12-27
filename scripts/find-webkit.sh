#!/usr/bin/env bash
# The compiled WebKitGTK that belongs to this checkout (its name has the version and a hash of
# build-webkitgtk.sh). Kept for good as a prerelease of that name on this private repo; until it has passed
# its check, only as an artifact of the run that compiled it (.github/workflows/webkit.yml, 90 days).
#   find-webkit.sh                 prints name=<name> and from=release | <run id> | nothing (not compiled)
#   find-webkit.sh get <folder>    downloads it there: the libraries (.tar.gz) and WebKit's source (.tar.xz)
# Needs gh with GH_TOKEN, and GITHUB_REPOSITORY.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
name="webkitgtk-$("$here/build-webkitgtk.sh" --version)-$(sha256sum "$here/build-webkitgtk.sh" | cut -c1-10)"
from="$(gh api "repos/$GITHUB_REPOSITORY/releases?per_page=100" --jq "[.[] | select(.tag_name == \"$name\" and (.draft | not))][0] | if . then \"release\" else empty end")"
[ -n "$from" ] || from="$(gh api "repos/$GITHUB_REPOSITORY/actions/artifacts?name=$name&per_page=20" \
  --jq '[.artifacts[] | select(.expired | not)][0].workflow_run.id // empty')"
if [ "${1:-}" != get ]; then echo "name=$name"; echo "from=$from"; exit; fi

case "$from" in
  '') echo "$name isn't compiled yet: push a commit with [compile webkit] to a claude/ branch" >&2; exit 1 ;;
  release) gh release download "$name" --repo "$GITHUB_REPOSITORY" -D "$2"; (cd "$2" && sha256sum -c SHA256SUMS.txt) ;;
  *) gh run download "$from" --repo "$GITHUB_REPOSITORY" -n "$name" -D "$2" ;;
esac
