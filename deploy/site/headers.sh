#!/bin/sh
# Turns the headers for every page in `_headers` into nginx's, so that they are written once.
# Cache-Control depends on the path: nginx.conf has it.
set -eu
awk '
  /^[^ ]/ { all = ($0 == "/*"); next }
  all && NF && $1 != "Cache-Control:" {
    sub(/^ +/, ""); at = index($0, ": ")
    if (at == 0 || /["$\\]/) { print "a header nginx would read differently: " $0 > "/dev/stderr"; exit 1 }
    printf "add_header %s \"%s\" always;\n", substr($0, 1, at - 1), substr($0, at + 2); n++
  }
  END { if (n < 5) exit 1 }
' "$1"
