//! The product and the fixed rules of the original installer.
//! Payload values come from the signed payload in the installer's signature
//! (TagExtractor::ExtractMetadata, token 0x060002ed); the Linux version carries them as constants.
//! The other constants are quoted from the decompiled methods named next to them (MECHANICS.md).

pub const PRODUCT_ID: &str = "9NKSQGP7F2NH";
pub const PACKAGE_FAMILY_NAME: &str = "5319275A.WhatsAppDesktop_cv1g1gvanyjgm";
pub const TITLE: &str = "WhatsApp";
pub const PUBLISHER: &str = "WhatsApp Inc.";
pub const INSTALLER_TYPE: &str = "WindowsUpdate";
/// payload.ratings.USK.level
pub const AGE_RATING: &str = "USK 12";
/// payload.autoUpdate as signed into this installer. Drives the window rules exactly like the
/// original (InstallViewModel::SetViewState, RVA 65020: Installed hides the action button only when true).
pub const PAYLOAD_AUTO_UPDATE: bool = false;
/// Linux addition the person asked for: keep WhatsApp in step with the Windows app in the background.
pub const BACKGROUND_UPDATES: bool = true;
/// Logo URL from payload.localized.*.logo. RunAsync (d__139) asks for it with `w=128`.
pub const LOGO_URL: &str = "https://store-images.s-microsoft.com/image/apps.8453.13655054093851568.4a371b72-2ce8-4bdb-9d83-be49894d3fa0.7f3687b9-847d-4f86-bb5c-c73259e2b38e";
pub const LOGO_WIDTH: u32 = 128;

/// MultiInstanceHandler::.cctor (token 0x060002e2) – one installer per product at a time.
pub const MUTEX_GUID: &str = "{f6bec8ba-58ff-4dfc-9981-2ec5ebd23734}";

/// Exit codes (InstallViewModel::SetViewState, HandleCompletedInstall, UpdateProgressText).
pub const EXIT_SUCCESS: i32 = 0;
pub const EXIT_REBOOT_REQUIRED: i32 = 3010;
pub const EXIT_CANCELLED: i32 = 1603;
pub const EXIT_NOT_INSTALLED: i32 = 1612;

/// ExtendedInitAsync (d__145): the loading view stays at least this long.
pub const MIN_LOADING_MS: u64 = 1500;

/// What WhatsApp is opened with on Linux (the Windows app shows the same web client).
pub const WEB_APP_URL: &str = "https://web.whatsapp.com";

pub const MARKET: &str = "DE";
pub const LANGUAGE: &str = "de-DE";
