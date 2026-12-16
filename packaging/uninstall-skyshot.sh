#!/usr/bin/env bash
# Removes Skyshot again. Started by double-clicking "Uninstall Skyshot"
# (Uninstall-Skyshot.desktop). Asks first; Enter alone keeps Skyshot. Pictures and videos stay.
set -uo pipefail

APP_ID="io.github.trantlion.Skyshot"
BOX="skyshot"
ACTIONS="open-settings capture-everything capture-area record-screen record-area"

AMBER=$'\e[38;2;215;179;117m'
MUTED=$'\e[38;2;154;154;168m'
BOLD=$'\e[1m'
OFF=$'\e[0m'

printf '\e]30;Uninstall Skyshot\a'

printf '%sRemove Skyshot?%s\n\n' "$BOLD" "$OFF"
printf 'Its shortcuts, settings and the small container are removed.\n'
printf 'Your pictures and videos stay where they are.\n\n'
printf '%sType %sy%s%s and press Enter to remove, or just press Enter to keep it: %s' \
    "$MUTED" "$AMBER$BOLD" "$OFF" "$MUTED" "$OFF"
read -r answer
case "$answer" in
    y|Y|yes|Yes|j|J|ja|Ja) ;;
    *) printf '\n%sSkyshot stays. You can close this window.%s\n' "$MUTED" "$OFF"; exit 0 ;;
esac

# Skyshot stops (a running recording is saved first)
pkill -INT -x skyshot 2>/dev/null || true
for _ in $(seq 1 15); do pgrep -x skyshot >/dev/null 2>&1 || break; sleep 0.2; done
pkill -KILL -x skyshot 2>/dev/null || true

# Its shortcuts leave KDE's list (System Settings → Shortcuts)
for action in $ACTIONS; do
    gdbus call --session --dest org.kde.kglobalaccel --object-path /kglobalaccel \
        --method org.kde.KGlobalAccel.unregister skyshot "$action" >/dev/null 2>&1 || true
done

# Its files (the folder with pictures and videos is never touched)
rm -rf "$HOME/.local/lib/skyshot" "$HOME/.local/share/skyshot" "$HOME/.local/share/fonts/skyshot" \
       "$HOME/.config/skyshot" "$HOME/.cache/skyshot"
rm -f "$HOME/.local/bin/skyshot" \
      "$HOME/.local/share/applications/$APP_ID.Background.desktop" \
      "$HOME/.local/share/applications/$APP_ID.Settings.desktop" \
      "$HOME/.config/autostart/$APP_ID.desktop" \
      "$HOME/.local/share/icons/hicolor/scalable/apps/$APP_ID.svg"
kbuildsycoca6 >/dev/null 2>&1 || true

# Its container
if command -v podman >/dev/null 2>&1 && podman container exists "$BOX" >/dev/null 2>&1; then
    distrobox rm --force "$BOX" >/dev/null 2>&1 || true
fi

printf '\n%sSkyshot is removed. You can close this window.%s\n' "$MUTED" "$OFF"
