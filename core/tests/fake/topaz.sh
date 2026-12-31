#!/usr/bin/env bash
# Stands in for "wine ffmpeg.exe" in tests: runs FAKE_FFMPEG with Topaz's filter replaced, so
# the whole Topaz route can run on a machine without a graphics card or a licence.
# FAKE_TOPAZ picks what it does: ok, black (a broken picture) or watermark (signed out).
# FAKE_LOG is a file that gets a line when each run starts and ends.
# The self-test (the only call with a test pattern as input) always gets a good answer.
set -euo pipefail
shift # ffmpeg.exe
mode=${FAKE_TOPAZ:-ok}
[[ " $* " == *" lavfi "* ]] && mode=ok
filter=null
[ "$mode" = black ] && filter="drawbox=t=fill:color=black"
if [ "$mode" = watermark ]; then
    echo "2026-01-01 00:00:00 1  INFO:  Adding watermark" >&2
fi
args=()
for a in "$@"; do
    args+=("$(sed -E "s/tvai_up=[^,]*/$filter/" <<<"$a")")
done
[ -z "${FAKE_LOG:-}" ] && exec "$FAKE_FFMPEG" "${args[@]}"
echo start >>"$FAKE_LOG"
"$FAKE_FFMPEG" "${args[@]}"
echo end >>"$FAKE_LOG"
