# WhatsApp für Linux (RaidPool OS)

Zwei Programme:

- **whatsapp** – die WhatsApp-App selbst: eigenes Fenster, das WhatsApp direkt anzeigt (wie die aktuelle
  Windows-App), ohne Browser. Anmeldung und Chats bleiben gespeichert, Links öffnen im normalen Browser,
  Downloads landen im Download-Ordner, der Fenstertitel zeigt ungelesene Chats, Benachrichtigungen,
  Mikrofon und Kamera sind erlaubt.
  Nach der Anmeldung startet sie unsichtbar im Hintergrund, Schließen blendet das Fenster nur aus. Die Zahl
  neuer Nachrichten steht am Symbol im Dock (Ubuntu Dock, Dash to Panel, KDE, RAIDPool OS). Ganz beenden:
  Rechtsklick auf das Symbol → Beenden, oder `whatsapp --quit`.
- **whatsapp-installer** – Nachbau des Windows-„WhatsApp Installer“: installiert die App mit Startmenü-Eintrag
  und hält sie aktuell. Er fragt im Microsoft Store dieselbe Produktnummer ab wie die Windows-App (9NKSQGP7F2NH);
  gibt es dort eine neuere Windows-Version, zeigt er „Aktualisieren“ bzw. aktualisiert im Hintergrund
  (täglicher systemd-Timer, sonst Autostart; zusätzlich beim Start von WhatsApp höchstens alle 6 h).
  Befehle: `--silent`, `--silent --update`, `--check`, `--uninstall`, `--screenshot bild.png`.

Startet die App nicht (z. B. fehlt WebKitGTK), öffnet der Startmenü-Eintrag WhatsApp ersatzweise im Browser.

Bauen unter Linux: `sh build-linux.sh`. Regeln und Belege: `MECHANICS.md`.
