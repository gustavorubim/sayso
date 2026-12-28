#!/bin/sh
# Stands in for a C compiler that is not there: it writes empty files. Enough for `cargo clippy`
# on another system's code (see ci.yml), which never looks at what the C compiler made.
out=''
while [ $# -gt 0 ]; do
  case "$1" in
    -o) out="$2"; shift ;;
    *.a) [ -n "$out" ] || out="$1" ;;
  esac
  shift
done
if [ -n "$out" ]; then printf '!<arch>\n' > "$out"; fi
