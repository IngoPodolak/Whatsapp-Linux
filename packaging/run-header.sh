#!/bin/sh
# WhatsApp für Linux – Installationsdatei.
# Ausführen:  chmod +x WhatsApp-Linux-Installer.run && ./WhatsApp-Linux-Installer.run
# Entpackt WhatsApp und den Installer in einen Zwischenordner und startet den Installer.
# Er richtet WhatsApp für den aktuellen Benutzer ein (ohne Administratorrechte).
set -e
TMP=$(mktemp -d "${TMPDIR:-/tmp}/whatsapp-linux.XXXXXX")
trap 'rm -rf "$TMP"' EXIT INT TERM
LINE=$(awk '/^__ARCHIVE_BELOW__$/ { print NR + 1; exit 0 }' "$0")
tail -n +"$LINE" "$0" | tar -xz -C "$TMP"
"$TMP/whatsapp-installer" "$@"
exit $?
__ARCHIVE_BELOW__
