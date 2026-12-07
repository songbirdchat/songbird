#!/bin/sh
# Sends commands to a running copy of the app (dev-run.sh) and prints what each did.
#
#   apps/desktop/scripts/dev-drive.sh <run-dir> "press New chat" "type ana" "key enter" "shot new-chat"
#
# The commands are in src/dev.rs. Screenshots and trees land in <run-dir>/drive/.
set -eu
run=${1:?usage: dev-drive.sh <run-dir> <command>...}
shift
d="$run/drive"
before=$(wc -l < "$d/results")
n=0
for c in "$@"; do
  printf '%s\n' "$c" >> "$d/commands"
  n=$((n + 1))
done
want=$((before + n))
i=0
while [ "$(wc -l < "$d/results")" -lt "$want" ] && [ "$i" -lt 300 ]; do
  sleep 0.2
  i=$((i + 1))
done
tail -n "$n" "$d/results"
