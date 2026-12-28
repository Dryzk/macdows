#!/bin/sh
# The default models use synthetic input and frames. Only the explicit
# --dock test shows real AppKit windows.
set -eu
here=$(CDPATH= cd "$(dirname "$0")" && pwd)
out="$here/../../../../target/mac-lab"
mkdir -p "$out"

case "${1:-}" in
    "") set -- -O2 ;;
    --sanitize) set -- -O1 -g -fsanitize=address,undefined ;;
    --dock)
        clang -mmacosx-version-min=14.0 -fobjc-arc -Wall -Werror -O2 \
            -framework AppKit -framework QuartzCore -framework Carbon \
            -framework ApplicationServices "$here/dock.m" -o "$out/dock"
        exec "$out/dock" ;;
    *) echo "Usage: $0 [--sanitize | --dock]" >&2; exit 2 ;;
esac
for model in clipboard_model ime_model motion stream_model drag_model camera_model scroll_model recovery_model detail_model; do
    clang -mmacosx-version-min=14.0 -fobjc-arc -Wall -Werror "$@" \
        -framework AppKit -framework CoreImage -framework ImageIO -framework QuartzCore \
        -framework Carbon -framework ApplicationServices -framework ScreenCaptureKit \
        -framework CoreMedia -framework CoreVideo "$here/$model.m" -o "$out/$model"
    "$out/$model"
done
