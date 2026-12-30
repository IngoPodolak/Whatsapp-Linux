//! Asks the Microsoft Store which WhatsApp version the Windows app currently gets.

use crate::payload;
use std::cmp::Ordering;
use std::fmt;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Version(pub [u32; 4]);

impl Version {
    pub fn parse(s: &str) -> Option<Version> {
        let mut v = [0u32; 4];
        let parts: Vec<&str> = s.trim().split('.').collect();
        if parts.is_empty() || parts.len() > 4 {
            return None;
        }
        for (i, p) in parts.iter().enumerate() {
            v[i] = p.parse().ok()?;
        }
        Some(Version(v))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.cmp(&other.0)
    }
}
impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}.{}", self.0[0], self.0[1], self.0[2], self.0[3])
    }
}

#[derive(Clone, Debug)]
pub struct StoreInfo {
    pub title: String,
    pub publisher: String,
    pub version: Version,
    pub package_size: u64,
}

#[derive(Debug)]
pub enum StoreError {
    Offline(String),
    Other(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Offline(s) | StoreError::Other(s) => f.write_str(s),
        }
    }
}

pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(30))
        .user_agent(concat!("whatsapp-installer-linux/", env!("CARGO_PKG_VERSION")))
        .build()
}

pub fn catalog_url() -> String {
    format!(
        "https://displaycatalog.mp.microsoft.com/v7.0/products?bigIds={}&market={}&languages={},en-US,neutral",
        payload::PRODUCT_ID,
        payload::MARKET,
        payload::LANGUAGE
    )
}

/// Reads the newest Windows package version of WhatsApp from the Store catalog.
pub fn fetch_latest() -> Result<StoreInfo, StoreError> {
    let resp = agent().get(&catalog_url()).call().map_err(|e| match e {
        ureq::Error::Transport(t) => StoreError::Offline(t.to_string()),
        ureq::Error::Status(code, _) => StoreError::Other(format!("Store antwortet mit {code}")),
    })?;
    let json: serde_json::Value =
        resp.into_json().map_err(|e| StoreError::Other(format!("Antwort unlesbar: {e}")))?;
    parse_catalog(&json).ok_or_else(|| StoreError::Other("Keine Paketversion im Store gefunden".into()))
}

pub fn parse_catalog(json: &serde_json::Value) -> Option<StoreInfo> {
    let product = json.get("Products")?.get(0)?;
    let loc = product.get("LocalizedProperties").and_then(|l| l.get(0));
    let title = loc
        .and_then(|l| l.get("ProductTitle"))
        .and_then(|t| t.as_str())
        .unwrap_or(payload::TITLE)
        .to_string();
    let publisher = loc
        .and_then(|l| l.get("PublisherName"))
        .and_then(|t| t.as_str())
        .unwrap_or(payload::PUBLISHER)
        .to_string();

    let mut best: Option<(Version, u64)> = None;
    for dsa in product.get("DisplaySkuAvailabilities")?.as_array()? {
        let Some(pkgs) = dsa.pointer("/Sku/Properties/Packages").and_then(|p| p.as_array()) else {
            continue;
        };
        for pkg in pkgs {
            let family = pkg.get("PackageFamilyName").and_then(|v| v.as_str()).unwrap_or("");
            if !family.eq_ignore_ascii_case(payload::PACKAGE_FAMILY_NAME) {
                continue;
            }
            let full = pkg.get("PackageFullName").and_then(|v| v.as_str()).unwrap_or("");
            // Name_Version_Arch_ResourceId_PublisherId
            let Some(ver) = full.split('_').nth(1).and_then(Version::parse) else { continue };
            let size = pkg.get("MaxDownloadSizeInBytes").and_then(|v| v.as_u64()).unwrap_or(0);
            if best.map_or(true, |(b, _)| ver > b) {
                best = Some((ver, size));
            }
        }
    }
    let (version, package_size) = best?;
    Some(StoreInfo { title, publisher, version, package_size })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_newest_package() {
        let j = serde_json::json!({"Products":[{"LocalizedProperties":[{"ProductTitle":"WhatsApp","PublisherName":"WhatsApp Inc."}],
          "DisplaySkuAvailabilities":[{"Sku":{"Properties":{"Packages":[
            {"PackageFullName":"5319275A.WhatsAppDesktop_2.2648.1.0_neutral_~_cv1g1gvanyjgm","PackageFamilyName":"5319275A.WhatsAppDesktop_cv1g1gvanyjgm","MaxDownloadSizeInBytes":5},
            {"PackageFullName":"5319275A.WhatsAppDesktop_2.2648.101.0_neutral_~_cv1g1gvanyjgm","PackageFamilyName":"5319275A.WhatsAppDesktop_cv1g1gvanyjgm","MaxDownloadSizeInBytes":7}]}}}]}]});
        let info = parse_catalog(&j).unwrap();
        assert_eq!(info.version.to_string(), "2.2648.101.0");
        assert_eq!(info.package_size, 7);
        assert!(Version::parse("2.2648.101.0") > Version::parse("2.2648.1.0"));
    }
}
