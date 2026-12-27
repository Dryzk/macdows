#!/bin/sh
# The standalone models use synthetic input and frames. This script
# does not launch the client or run the interactive desktop examples.
set -eu
here=$(CDPATH= cd "$(dirname "$0")" && pwd)
out="$here/../../../../target/mac-lab"
mkdir -p "$out"

case "${1:-}" in
    "") set -- -O2 ;;
    --sanitize) set -- -O1 -g -fsanitize=address,undefined ;;
    *) echo "Usage: $0 [--sanitize]" >&2; exit 2 ;;
esac
for model in ime_model motion stream_model drag_model camera_model scroll_model recovery_model; do
    clang -mmacosx-version-min=14.0 -fobjc-arc -Wall -Werror "$@" \
        -framework AppKit -framework CoreImage -framework QuartzCore \
        -framework Carbon -framework ApplicationServices -framework ScreenCaptureKit \
        -framework CoreMedia -framework CoreVideo "$here/$model.m" -o "$out/$model"
    "$out/$model"
done
