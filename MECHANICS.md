# WhatsApp-Installer – Linux-Version: Regelblatt

Original: `WhatsApp Installer.exe` = Microsoft "Store Installer" 22609.1501.4.0, assembly `StoreInstaller`
(.NET Framework 4.7.2, WPF, IL-only, AnyCPU).

## 0. How it was decompiled

- Ghidra (`native_function_pseudocode`) on the PE: the only machine code is the entry stub
  `entry` @ **0x4b28aa** → `_CorExeMain()` (evidence ev_3287c76a…). Everything else is .NET IL, which
  Ghidra cannot turn into functions (0x40e2cc = TagExtractor::ExtractMetadata body: "could not disassemble").
- So every rule below was read from the **IL of the named .NET method** (managed_members_list with IL;
  ILSpy is not installed). Addresses are given as metadata token and/or RVA of the method body.
  Evidence: ev_6407de90… (assembly), ev_b3c3ce5d… (TagExtractor), ev_5a4dcbcf… (progress, inventory),
  ev_1d1af911… (MultiInstanceHandler), ev_cb581621… (InstallViewModel, MainWindow, Launcher),
  ev_9918648… (InstallViewState), ev_a962803c… (IncompatibilityReason, LaunchProductAsync),
  ev_268f6e85… (ExtendedInitAsync, AutoClose, RunAsync).

## 1. Which app is installed – signed payload

`TagExtractor::RetrieveMetadata` (0x060002eb, RVA 57788): certificate with issuer `CN=Unknown issuer`,
subject `CN=Dummy certificate`, extension OID `1.3.6.1.4.1.11129.2.1.9999`.
`TagExtractor::ExtractMetadata` (0x060002ed, RVA 58060), constants from `.cctor` (0x060002ef, RVA 58492):

| rule | value |
|---|---|
| header tag | `MSStoreTag001` (UTF-8, 13 bytes) |
| layout | tag · int32 sigLen · signature · int32 payloadLen · raw-deflate JSON · (last 1024 bytes: untrusted web ids) |
| size limit | each length must be < 16384 (MAX_PAYLOAD_SIZE) |
| UNTRUSTED_PAYLOAD_SIZE | 1024 |
| signature check | RSA PKCS#1 v1.5 + SHA-256 over the compressed payload, key from `StoreInstallerPublicKey.bin` |

Decoded payload: productId `9NKSQGP7F2NH`, pfns `5319275A.WhatsAppDesktop_cv1g1gvanyjgm`, title WhatsApp,
publisher WhatsApp Inc., installerType `WindowsUpdate`, autoUpdate **false**, cid `website_cta_psi`,
ratings.USK 12. → `src/payload.rs`.
`RunAsync` (d__139) requests the logo with query `w=128`. → `LOGO_WIDTH = 128`.

## 2. Command line and single instance – `MultiInstanceHandler`

| rule | source | Linux build |
|---|---|---|
| `--silent`, `--allusers`, `--uninstall`, compared with OrdinalIgnoreCase | IsSilentInstall 0x060002d5 (RVA 56512), IsAllUsersInstall 0x060002d6, IsUninstallMode 0x060002d7 | `eq_ignore_ascii_case` |
| one instance per product: mutex `Global\{f6bec8ba-58ff-4dfc-9981-2ec5ebd23734}-<PRODUCTID upper>`, `WaitOne(0)` (no wait), abandoned mutex counts as owned | .ctor 0x060002d4 (RVA 56320), .cctor 0x060002e2 | lock file with the same name in `$XDG_RUNTIME_DIR`, `try_lock` |
| uninstall: "No-op; exiting with success" | MainWindow::.ctor (RVA 59136) | removes its own files (deviation, needed on Linux) |
| result keys only written in all-users mode | Exit 0x060002d8, SetExitCode 0x060002d9 | always written (per-user) |

## 3. Window states – `InstallViewModel`

`InstallViewState` (0x0200005c): Loading 0, ReadyToInstall 1, UpdateAvailable 2, Starting 3, InProgress 4,
Installed 5, Incompatible 6, RedirectToStore 7, LaunchingApp 8, FailedToLaunch 9.

`SetViewState` (RVA 65020):
- nothing happens if the state is unchanged
- **action button text**: 1 Installieren · 2 Aktualisieren · 5 Öffnen · 6 Erneut versuchen · 9 Installiert · all others Abbrechen
- **appearance**: primary (accent) for 1, 2, 5, 6; secondary otherwise
- **enabled**: everything except 9 (FailedToLaunch)
- **hidden**: 0, 7, 8; 6 when the reason has no retry; 5 when payload.autoUpdate is true (WhatsApp: false → visible)
- **progress bar** visible only in 3 and 4, indeterminate in 3 and 4; value reset to 1.0 for 5, else 0
- **secondary button** only in 6 when the reason has a secondary action
- silent mode: ReadyToInstall without autoInstall, UpdateAvailable without autoUpdate, Incompatible, RedirectToStore
  close the window: exit 0 for Installed, **1612** otherwise

`HandleActionButtonClickAsync` (RVA 67856): 1,2 → install · 3,4 → cancel · 5 → launch · 6 → retry.
`get_IsInstalling` (RVA 67976): state 3 or 4.
`get_ShowCloseConfirmation` (RVA 68123): installing, Windows-Update installer, not silent →
"Möchten Sie die Installation abbrechen?" Ja / Nein.

`ExtendedInitAsync` (d__145): `Task.Delay(1500)` → loading view stays **≥ 1500 ms**; `_autoInstall` = true
unless the age-rating check fails (and always in silent mode) → install starts by itself.
Linux build: autoInstall only on Linux (on Windows the button stays, see §6).

## 4. Progress texts – `UpdateProgressText` (RVA 68360), `FormatDownloadDetails` (RVA 69664)

Only applied while the state is InProgress (4).

| install state | status | details | value | indeterminate |
|---|---|---|---|---|
| Starting | Download wird gestartet… | – | unchanged | yes |
| Downloading, PercentComplete = 0 | Download wird gestartet… | – | unchanged | yes |
| Downloading | Wird heruntergeladen… (round(100·b/s) %) | "{b/1048576:0.0} MB von {s/1048576:0.0} MB heruntergeladen" | b/s (0..1) | no |
| InProgress (installing) | Wird installiert… | – | 1.0 | yes |
| Paused | Angehalten | – | unchanged | – |

b = BytesDownloaded, s = DownloadSizeInBytes; edge case quoted from IL: if b + 1 = s and s > 1, b := 1.
Progress value scale is **0..1**, MB divisor **1048576**, format `0.0` (German comma).

`InstallProgressAggregator` (ctor 0x06000588 RVA 101320, Update 0x0600058b RVA 101772):
weights = package sizes (≤ 0 → 0; all 0 → each 1); per-part percent clamped 0..100 and never lower;
overall = Σ(p/100·w)/Σw·100; overall never lower than the last value. → `src/progress.rs` (feeds PercentComplete).

## 5. End of an install

`HandleCompletedInstall` (RVA 69744):
- HRESULT 0x8A150009…0x8A15000B (−1978334967 … −1978334965, reboot required) → Installed + "Starten Sie ihren PC neu…", exit **3010**
  (not reachable on Linux: no reboot is ever needed)
- otherwise silent → exit 0; window → **LaunchingApp** "{Title} wird geöffnet..." + OpeningAppDetails, then launch
`LaunchProductAsync` (d__169): success → AutoCloseWindow(0) = window closes;
failure → **FailedToLaunch** "Die App konnte nicht geöffnet werden" / "Wechseln Sie zum Startmenü, um es zu öffnen."
Cancel (`UpdateProgressText`, InstallState.Canceled): silent → exit **1603**; window → back to the
ready state (ReadyToInstall or UpdateAvailable) with empty texts.

`IncompatibilityReason::.cctor`: DeviceOffline = "Sie scheinen offline zu sein" / "Überprüfen Sie die Verbindung…",
secondary "Netzwerkeinstellungen" (ms-settings:network), retry **yes**; GenericError (Expired, UnknownInstallerType)
retry no; RegionNotAvailable secondary "Einstellungen öffnen", retry yes; ArchitectureNotSupported retry no;
OsVersionNotSupported secondary "Auf Updates überprüfen", retry yes.
Linux: offline → DeviceOffline (network settings via gnome-control-center / KDE / nm-connection-editor);
Store error → GenericError; Linux install error → ErrorWpmInstallerError texts with retry (estimated);
not on Linux → ArchitectureNotSupported-like.

## 6. Inventory and updates

`RegistryWriter::WriteResultKeys` (0x060004ef, RVA 92280): only when payload.autoUpdate; key
`HKLM\SOFTWARE\Microsoft\StoreInstaller\Inventory\<PFN>`: `Status` (0 for exit 0 or 3010), `Version`
`{Major}.{Minor}.{Build}.{Revision}`, `LastUpdatedUTC`. Linux: `~/.local/share/whatsapp-linux/inventory.json`.

Update source. The original installs through WPM / Windows Update / Package Retrieval Service and asks
`storesdk.dsx.mp.microsoft.com/v8.0/Sdk/products/contentId`. Linux has none of these, so the build asks the
public Store catalog for the same product id (estimated endpoint, verified live 2026-12-30 → 2.2648.101.0):
`https://displaycatalog.mp.microsoft.com/v7.0/products?bigIds=9NKSQGP7F2NH&market=DE&languages=de-DE,en-US,neutral`;
newest `PackageFullName` of the WhatsApp family = Windows version. Installed + newer → UpdateAvailable.

Linux additions (the person asked for Windows-like updates; payload autoUpdate is false, so these are new):
systemd user timer (5 min after login, every 24 h) or XDG autostart, plus a quiet check from the launcher
at most every 6 h – all estimated.

## 7. Window – `mainwindow.baml`

512 × 296, NoResize, CenterScreen, caption 43, content padding 21,22, command area padding 21,0,
buttons 160 wide, shimmer with 1 s cycle (bars 180/120/140/220/160). Logo size 64 and font sizes: estimated.

## 8. Linux install steps (new)

1. Store query (Loading) · 2. icon download from the payload logo URL (real bytes → download progress) ·
3. copy of the installer and of the WhatsApp app (`bin/whatsapp`) · 4. launcher: the WhatsApp app first; if it
cannot start, WhatsApp Web in a browser app window (Chromium/Chrome/Brave/Edge/Vivaldi `--app=`, Flatpak,
then Firefox, then xdg-open) · 5. start-menu entry · 6. update schedule · 7. inventory.

## 9. The WhatsApp app (`src/whatsapp.rs`, new – not part of the original installer)

The original file is only the Store installer; the Windows WhatsApp app it downloads shows the WhatsApp web
client. The Linux app does the same in its own window (WebKitGTK on Linux, WebView2 on Windows), no browser.
All values estimated: window 1100 × 760 (min 640 × 480); Chrome-like user agent (WhatsApp Web refuses
unknown browsers); stays inside for whatsapp.com / whatsapp.net / fbcdn.net, other links open in the system
browser; downloads into the XDG download folder without overwriting; permissions: notifications, microphone,
camera allowed, location default (denied); one window at a time; title = page title ("(3) WhatsApp").
