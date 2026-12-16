#!/usr/bin/env bash
# Installs (or updates) Skyshot for the current user on SteamOS Desktop Mode.
#
# People don't run this by hand: they double-click "Install Skyshot" (Install-Skyshot.desktop from
# the GitHub release page), which opens Konsole and runs this script. What they see: four plain
# steps, then Done, or what went wrong and what to do.
#
# What it does:
#   1. a small Arch Linux container "skyshot" (distrobox, part of SteamOS since 3.5) with only what
#      Skyshot needs to run
#   2. downloads the ready-made Skyshot from the latest GitHub release
#   3. the hidden app entry that lets KWin give Skyshot silent screenshots, Skyshot Settings in the
#      app launcher, the icon, the fonts, starting with Desktop Mode
#   4. starts Skyshot
# Running it again updates Skyshot; settings and shortcuts stay.
set -uo pipefail

REPO="Trantlion/skyshot"
APP_ID="io.github.trantlion.Skyshot"
BOX="skyshot"
INSTALL_DIR="$HOME/.local/lib/skyshot"
DATA_DIR="$HOME/.local/share/skyshot"
BIN_DIR="$HOME/.local/bin"
APPS_DIR="$HOME/.local/share/applications"
AUTOSTART_DIR="$HOME/.config/autostart"
LOG="$HOME/.cache/skyshot-install.log"
ASSET="skyshot-x86_64.tar.gz"
# What Skyshot needs inside its container – only that: no Rust, no source code, and not the big
# "gst-plugins-bad" collection (about 70 extra libraries for formats Skyshot never uses). The parts
# of it Skyshot does use (video parsers, VA) are in gst-plugins-bad-libs; WebP pictures are saved
# through the small webp-pixbuf-loader.
PACKAGES="gtk4 gtk4-layer-shell gstreamer gst-plugins-base gst-plugins-good gst-plugins-bad-libs \
gst-plugin-pipewire gst-plugin-va mesa libxkbcommon webp-pixbuf-loader inter-font adwaita-icon-theme"
# Free space needed while installing (the downloaded packages are deleted again at the end of
# step 1). A fresh install takes about 1.33 GB afterwards (the container plus its basic Linux);
# the downloads come on top while installing.
NEED_MB=2000
# Runs inside the container, as the user, in step 1 (first install and every update):
#  - manuals, help files and translations of the parts aren't unpacked (Skyshot speaks English)
#  - Skyshot's packages are installed or updated
#  - what distrobox's own setup brought but Skyshot doesn't use is removed again: every language
#    format of the world (glibc-locales, 222 MB), perl (72 MB), Intel graphics drivers (44 MB),
#    tools for building programs (binutils, 44 MB)
#  - only the language the computer uses is set up
#  - the downloaded package files are deleted
CONTAINER_SETUP=$(cat <<SETUP
set -e
if ! grep -q '^NoExtract *= *usr/share/locale' /etc/pacman.conf; then
    sudo sed -i '/^\[options\]/a NoExtract = usr/share/locale/* usr/share/doc/* usr/share/man/* usr/share/info/* usr/share/help/* usr/share/gtk-doc/*' /etc/pacman.conf
fi
sudo pacman -Syu --noconfirm --needed $PACKAGES
for extra in glibc-locales perl vulkan-intel binutils; do
    if pacman -Q "\$extra" >/dev/null 2>&1; then sudo pacman -Rdd --noconfirm "\$extra"; fi
done
lang="\${LANG:-en_US.UTF-8}"
case "\$lang" in
    C|C.*|POSIX) lang="en_US.UTF-8" ;;
esac
lang="\${lang%%.*}.UTF-8"
if ! locale -a 2>/dev/null | grep -qix "\${lang%%.*}.utf8"; then
    printf '%s UTF-8\n' "\$lang" | sudo tee /etc/locale.gen >/dev/null
    sudo locale-gen >/dev/null
fi
sudo sh -c 'rm -rf /var/cache/pacman/pkg/*'
SETUP
)

# ---------- Looks ----------
AMBER=$'\e[38;2;215;179;117m'
RED=$'\e[38;2;240;112;112m'
MUTED=$'\e[38;2;154;154;168m'
WHITE=$'\e[38;2;245;240;246m'
BOLD=$'\e[1m'
OFF=$'\e[0m'

printf '\e]30;Install Skyshot\a' # the window's title

mkdir -p "$(dirname "$LOG")"
: > "$LOG"

STEPS=("Making a small home for Skyshot" "Downloading Skyshot" \
       "Setting up the shortcuts and permissions" "Starting Skyshot")

# The step in progress: amber dot, name in bold
now() { printf '  %s●%s %s%s/4  %s…%s' "$AMBER$BOLD" "$OFF" "$AMBER" "$1" "${STEPS[$1-1]}" "$OFF"; [ -n "${2:-}" ] && printf '%s%s%s' "$MUTED" "$2" "$OFF"; printf '\n'; }
# A finished step replaces the line above it
done_step() { printf '\e[1A\e[2K  %s✓%s %s/4  %s' "$WHITE$BOLD" "$OFF" "$1" "${STEPS[$1-1]}"; [ -n "${2:-}" ] && printf '%s%s%s' "$MUTED" "$2" "$OFF"; printf '\n'; }
# A step that failed: red, the reason in plain words, what to do. Then stop.
fail() {
    local step="$1" why="$2" todo="$3"
    printf '\e[1A\e[2K  %s✕ %s/4  %s – %s%s\n\n' "$RED$BOLD" "$step" "${STEPS[$step-1]}" "$why" "$OFF"
    printf '%sSkyshot couldn’t be installed.%s\n' "$RED$BOLD" "$OFF"
    printf '%s\n' "$todo"
    printf '%sNothing else was changed. You can close this window.%s\n' "$MUTED" "$OFF"
    printf '%s(Details for anyone helping you: %s)%s\n' "$MUTED" "$LOG" "$OFF"
    exit 1
}
early_fail() { # before the steps start
    printf '%sSkyshot couldn’t be installed.%s\n%s\n' "$RED$BOLD" "$OFF" "$1"
    printf '%sNothing was changed. You can close this window.%s\n' "$MUTED" "$OFF"
    exit 1
}

# ---------- Before anything: is this the right place? ----------
case "${XDG_CURRENT_DESKTOP:-}" in
    *KDE*) ;;
    *) early_fail "Skyshot works in Desktop Mode on SteamOS. Please switch to Desktop Mode and double-click “Install Skyshot” again." ;;
esac
if ! command -v distrobox >/dev/null 2>&1 || ! command -v podman >/dev/null 2>&1; then
    early_fail "This SteamOS is too old for Skyshot (it needs SteamOS 3.5 or newer). Please update SteamOS and try again."
fi
FREE_KB=$(df --output=avail -k "$HOME" 2>/dev/null | tail -n 1 | tr -d ' ')
if [ -n "$FREE_KB" ] && [ "$FREE_KB" -lt $((NEED_MB * 1024)) ]; then
    early_fail "There isn’t enough free space. Installing needs about 2 GB free; afterwards Skyshot takes about 1.3 GB. Please free some space and try again."
fi

# Which version is the newest, and which one is installed?
NEW=$(curl -fsSL --max-time 20 "https://api.github.com/repos/$REPO/releases/latest" 2>>"$LOG" \
      | sed -n 's/.*"tag_name": *"v\{0,1\}\([^"]*\)".*/\1/p' | head -n 1)
if [ -z "$NEW" ]; then
    early_fail "There’s no connection to GitHub. Check that you’re online, then double-click “Install Skyshot” again."
fi
OLD=$(cat "$DATA_DIR/version" 2>/dev/null || true)

if [ -n "$OLD" ] && [ "$OLD" != "$NEW" ]; then
    printf '%sSkyshot %s is installed – updating to %s%s\n' "$WHITE$BOLD" "$OLD" "$NEW" "$OFF"
    printf '%sYour settings and shortcuts stay as they are.%s\n\n' "$MUTED" "$OFF"
elif [ -n "$OLD" ]; then
    printf '%sSkyshot %s – installing again%s\n' "$WHITE$BOLD" "$NEW" "$OFF"
    printf '%sYour settings and shortcuts stay as they are.%s\n\n' "$MUTED" "$OFF"
else
    printf '%sSkyshot %s – installing%s\n\n' "$WHITE$BOLD" "$NEW" "$OFF"
fi

# ---------- 1/4 The container ----------
if podman container exists "$BOX" >/dev/null 2>&1; then
    now 1
    if ! distrobox enter "$BOX" -- sh -c "$CONTAINER_SETUP" >>"$LOG" 2>&1; then
        fail 1 "its parts couldn’t be updated" "Check that you’re online, then double-click “Install Skyshot” again."
    fi
    done_step 1 "   (already there)"
else
    now 1 "   (first time: a few minutes)"
    if ! distrobox create --yes --name "$BOX" --image docker.io/library/archlinux:latest >>"$LOG" 2>&1; then
        fail 1 "it couldn’t be created" "Check that you’re online and have about 2 GB free, then double-click “Install Skyshot” again."
    fi
    if ! distrobox enter "$BOX" -- sh -c "$CONTAINER_SETUP" >>"$LOG" 2>&1; then
        distrobox rm --force "$BOX" >>"$LOG" 2>&1 # nothing half-made stays behind
        fail 1 "its parts couldn’t be downloaded" "Check that you’re online, then double-click “Install Skyshot” again."
    fi
    done_step 1
fi

# ---------- 2/4 Skyshot itself ----------
now 2
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
if ! curl -fsSL --max-time 300 -o "$TMP/$ASSET" "https://github.com/$REPO/releases/latest/download/$ASSET" 2>>"$LOG"; then
    fail 2 "no connection to GitHub" "Check that you’re online, then double-click “Install Skyshot” again."
fi
if ! tar -xzf "$TMP/$ASSET" -C "$TMP" 2>>"$LOG" || [ ! -x "$TMP/skyshot/skyshot" ]; then
    fail 2 "the download was damaged" "Please double-click “Install Skyshot” again."
fi
done_step 2

# ---------- 3/4 Shortcuts, permissions, launcher, icon ----------
now 3
{
    # The running Skyshot steps aside first (it saves a running recording and gives its
    # shortcuts back), then the new one takes its place.
    pkill -INT -x skyshot 2>/dev/null || true
    for _ in $(seq 1 15); do pgrep -x skyshot >/dev/null 2>&1 || break; sleep 0.2; done

    SRC="$TMP/skyshot"
    install -Dm755 "$SRC/skyshot" "$INSTALL_DIR/skyshot"
    install -Dm644 "$SRC/data/sounds/shutter.wav" "$DATA_DIR/sounds/shutter.wav"
    install -Dm644 "$SRC/data/icons/$APP_ID.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/$APP_ID.svg"
    mkdir -p "$HOME/.local/share/fonts/skyshot"
    cp -r "$SRC/data/fonts/." "$HOME/.local/share/fonts/skyshot/"

    # The small launcher outside the container that starts Skyshot inside it (always made anew,
    # so it points at this container)
    mkdir -p "$BIN_DIR"
    rm -f "$BIN_DIR/skyshot"
    distrobox enter "$BOX" -- sh -c "fc-cache -f \"\$HOME/.local/share/fonts\" >/dev/null 2>&1; distrobox-export --bin \"$INSTALL_DIR/skyshot\" --export-path \"$BIN_DIR\""
} >>"$LOG" 2>&1
if [ ! -x "$INSTALL_DIR/skyshot" ]; then
    fail 3 "Skyshot couldn’t be copied into place" "Please double-click “Install Skyshot” again."
fi
if [ ! -x "$BIN_DIR/skyshot" ]; then
    fail 3 "the launcher couldn’t be made" "Please double-click “Install Skyshot” again."
fi

mkdir -p "$APPS_DIR" "$AUTOSTART_DIR"
# KWin gives silent screenshots and recordings only to programs listed with this permission; it
# recognises the program by the path in Exec.
cat > "$APPS_DIR/$APP_ID.Background.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Skyshot (background)
Comment=Takes screenshots and recordings when you press a shortcut
Exec=$INSTALL_DIR/skyshot
NoDisplay=true
X-KDE-DBUS-Restricted-Interfaces=org.kde.KWin.ScreenShot2
X-KDE-Wayland-Interfaces=zkde_screencast_unstable_v1
EOF
cat > "$APPS_DIR/$APP_ID.Settings.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Skyshot Settings
GenericName=Screenshot settings
Comment=Where screenshots and recordings go, how they are named, and more
Exec=$BIN_DIR/skyshot --settings
Icon=$APP_ID
Terminal=false
Categories=Settings;Utility;
Keywords=screenshot;screen recording;skyshot;
StartupWMClass=$APP_ID.Settings
EOF
# Starting with Desktop Mode (switched off in Settings = Hidden=true; that choice is kept)
WAS_OFF=""
grep -qx 'Hidden=true' "$AUTOSTART_DIR/$APP_ID.desktop" 2>/dev/null && WAS_OFF="yes"
cat > "$AUTOSTART_DIR/$APP_ID.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Skyshot
Comment=Screenshots and recordings with Super + Shift + 3, 4, 5 and 6
Exec=$BIN_DIR/skyshot
Terminal=false
OnlyShowIn=KDE;
X-KDE-autostart-phase=2
EOF
[ -n "$WAS_OFF" ] && echo "Hidden=true" >> "$AUTOSTART_DIR/$APP_ID.desktop"
kbuildsycoca6 >>"$LOG" 2>&1 || true
echo "$NEW" > "$DATA_DIR/version"
done_step 3

# ---------- 4/4 Start ----------
now 4
setsid "$BIN_DIR/skyshot" >/dev/null 2>&1 < /dev/null &
STARTED=""
for _ in $(seq 1 40); do # up to 8 s (the container may need to wake up)
    sleep 0.2
    if pgrep -x skyshot >/dev/null 2>&1; then STARTED="yes"; break; fi
done
if [ -z "$STARTED" ]; then
    fail 4 "it didn’t start" "Log out and back in to Desktop Mode: Skyshot then starts by itself."
fi
done_step 4

# ---------- Done ----------
printf '\n%sDone. Skyshot %s is ready.%s\n\n' "$AMBER$BOLD" "$NEW" "$OFF"
printf '  %sSuper + Shift + 3%s   Screenshot of everything\n' "$BOLD" "$OFF"
printf '  %sSuper + Shift + 4%s   Screenshot of an area or a window\n' "$BOLD" "$OFF"
printf '  %sSuper + Shift + 5%s   Record the whole screen\n' "$BOLD" "$OFF"
printf '  %sSuper + Shift + 6%s   Record an area or a window\n' "$BOLD" "$OFF"
printf '  %sSuper + Shift + 1%s   Skyshot Settings\n\n' "$BOLD" "$OFF"
printf '%sPictures and videos go to your Desktop. Skyshot starts by itself%s\n' "$MUTED" "$OFF"
printf '%swith Desktop Mode. You can close this window.%s\n' "$MUTED" "$OFF"
