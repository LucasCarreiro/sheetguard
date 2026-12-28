#!/usr/bin/env bash
set -euo pipefail

contract="$1"
delivery="$2"
report="$(basename "$delivery").html"

status=0
sheetguard check --contract "$contract" --output "$report" "$delivery" || status=$?

mkdir -p accepted rejected
case "$status" in
  0)
    mv "$delivery" accepted/
    rm "$report"
    ;;
  1)
    mv "$delivery" "$report" rejected/
    ;;
  *)
    echo "$delivery was not checked and stays where it is" >&2
    exit "$status"
    ;;
esac
