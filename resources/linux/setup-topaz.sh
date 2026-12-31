#!/usr/bin/env bash
# Sets up Topaz Video AI 7.1.5 for Upscale on Linux (NVIDIA, x86_64). Topaz has no Linux
# version: this puts its Windows build in a Wine prefix of its own, where Upscale runs its
# command-line ffmpeg. No root needed; nothing outside Upscale's data folder is changed.
#
#   setup-topaz.sh             download and install, then open Topaz to sign in
#   setup-topaz.sh --sign-in   only open Topaz (sign in again, or download a model)
#   setup-topaz.sh --no-open   install without opening Topaz
#
# You need your own Topaz Video AI licence. Without signing in, Topaz watermarks its output, and
# Upscale refuses to use it.
set -euo pipefail

# Both downloads are fixed versions, checked against these hashes.
WINE_URL=https://github.com/HyperRamzey/topaz-video-linux/releases/download/v0.2/wine-topaz-11.22.c9afae1-x86_64.tar.zst
WINE_SHA=3de8e34c416d1d7f6db5cabba8cb61800da0f46eae58050942ce3157369b1313
# Topaz's own download, linked from its 7.1.5 release post. Topaz publishes no hash: this is
# the file as downloaded on 2026-12-30.
MSI_URL=https://downloads.topazlabs.com/deploy/TopazVideoAI/7.1.5/TopazVideoAI-7.1.5.msi
MSI_SHA=9c851773897e6921b52b158b0cb78d5002901b2d04da040c5a97262ff74e5f24

ROOT=${UPSCALE_TOPAZ_ROOT:-${XDG_DATA_HOME:-$HOME/.local/share}/com.upscale.app/topaz}
WINE_DIR=$ROOT/wine
C=$ROOT/prefix/drive_c
APP="$C/Program Files/Topaz Labs LLC/Topaz Video AI"
DATA="$C/ProgramData/Topaz Labs LLC/Topaz Video AI"

export WINEPREFIX=$ROOT/prefix
export WINEDEBUG=${WINEDEBUG:--all}
export WINEDLLOVERRIDES="winemenubuilder.exe=d;mscoree=d;mshtml=d"
# The Vulkan renderer names the real graphics card; Topaz's window only repaints with OpenGL
export WINE_D3D_CONFIG=renderer=vulkan QSG_RHI_BACKEND=opengl
# KDE and others set this for Linux Qt apps; Topaz's Windows Qt can't use those plugins
unset QT_QPA_PLATFORM

say() { printf '%s\n' "$*"; }
die() { printf 'setup-topaz: %s\n' "$*" >&2; exit 1; }
wine() { "$WINE_DIR/bin/wine" "$@"; }

fetch() { # url sha256 file
    if [ -f "$3" ] && echo "$2  $3" | sha256sum --check --status; then return; fi
    say "Downloading ${1##*/} ..."
    curl --fail --location --retry 3 --progress-bar --output "$3" "$1"
    echo "$2  $3" | sha256sum --check --status ||
        { rm -f "$3"; die "${1##*/} doesn't match its expected SHA-256; it was deleted"; }
}

install_wine() {
    [ -x "$WINE_DIR/bin/wine" ] && return
    fetch "$WINE_URL" "$WINE_SHA" "$DOWNLOADS/wine.tar.zst"
    say "Unpacking Wine ..."
    rm -rf "$WINE_DIR.new"
    mkdir -p "$WINE_DIR.new"
    tar -xf "$DOWNLOADS/wine.tar.zst" -C "$WINE_DIR.new" --strip-components=2
    mv "$WINE_DIR.new" "$WINE_DIR"
}

install_topaz() {
    [ -f "$APP/ffmpeg.exe" ] && return
    fetch "$MSI_URL" "$MSI_SHA" "$DOWNLOADS/topaz.msi"
    say "Creating the Wine prefix ..."
    timeout 180 "$WINE_DIR/bin/wine" wineboot -u >/dev/null 2>&1 || die "wineboot failed"
    say "Installing Topaz Video AI 7.1.5 ..."
    # An administrative install only unpacks. The normal one runs a 32-bit helper and hangs in
    # this 64-bit Wine; what it would do besides (settings, folders) is done below.
    rm -rf "$C/upscale-setup"
    mkdir -p "$C/upscale-setup"
    cp "$DOWNLOADS/topaz.msi" "$C/upscale-setup/topaz.msi"
    timeout 300 "$WINE_DIR/bin/wine" msiexec /a 'C:\upscale-setup\topaz.msi' /qn \
        'TARGETDIR=C:\upscale-setup\files' >/dev/null 2>&1 || die "unpacking the installer failed"
    local files="$C/upscale-setup/files"
    mkdir -p "$DATA" "$(dirname "$APP")"
    cp -rn "$files/Topaz Labs LLC/Topaz Video AI/." "$DATA/"
    cp -n "$files"/*.ttf "$C/windows/Fonts/"
    cat >"$C/upscale-setup/topaz.reg" <<'REG'
Windows Registry Editor Version 5.00

[HKEY_LOCAL_MACHINE\Software\Topaz Labs LLC\Topaz Video AI]
"ModelDir"="C:\\ProgramData\\Topaz Labs LLC\\Topaz Video AI\\models\\"
"veaiDataFolder"="C:\\ProgramData\\Topaz Labs LLC\\Topaz Video AI\\models\\"
"InstallDir"="C:\\Program Files\\Topaz Labs LLC\\Topaz Video AI\\"

[HKEY_CURRENT_USER\Software\Topaz Labs LLC\Topaz Video AI]
"veaiDataFolder"="C:\\ProgramData\\Topaz Labs LLC\\Topaz Video AI\\models\\"
REG
    wine reg import 'C:\upscale-setup\topaz.reg' >/dev/null 2>&1 || die "writing Topaz's settings failed"
    # Last, so an interrupted setup starts over
    mv "$files/PFiles/Topaz Labs LLC/Topaz Video AI" "$APP"
    rm -rf "$C/upscale-setup"
}

open_topaz() {
    [ -f "$APP/Topaz Video AI.exe" ] || die "Topaz isn't installed yet: run setup-topaz.sh first"
    say "Opening Topaz Video AI. Sign in with your Topaz account, then close it."
    (cd "$APP" && wine "./Topaz Video AI.exe" >/dev/null 2>&1) || true
    if [ -f "$DATA/models/auth.tpz" ]; then
        say "Signed in. Upscale can use Topaz now."
    else
        die "not signed in yet: run setup-topaz.sh --sign-in to try again"
    fi
}

[ "$(uname -sm)" = "Linux x86_64" ] || die "this is for Linux on x86_64"
for tool in curl tar zstd sha256sum; do
    command -v "$tool" >/dev/null || die "$tool is not installed"
done

case ${1:-} in
--sign-in)
    open_topaz
    ;;
"" | --no-open)
    DOWNLOADS=$ROOT/downloads
    mkdir -p "$DOWNLOADS"
    install_wine
    install_topaz
    rm -rf "$DOWNLOADS"
    say "Topaz Video AI 7.1.5 is installed in $ROOT."
    [ "${1:-}" = --no-open ] || open_topaz
    ;;
*)
    die "unknown option: $1"
    ;;
esac
