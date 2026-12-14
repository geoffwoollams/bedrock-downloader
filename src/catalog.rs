//! The Minecraft Bedrock versions this app knows.
//!
//! UWP builds (.appx) are bundled in the binary (data/versions.json). UWP builds stopped when Minecraft moved to GDK
//! packages, so that list doesn't change. Each entry names its Windows Update update ID, which Microsoft's update
//! service turns into a download link, and the package's file name, size, SHA-1 and date, recorded from Microsoft's
//! servers when the list was made (scripts/gather-versions.py).
//!
//! GDK builds (.msixvc) come from a community-maintained list published on GitHub, read at run time (never bundled)
//! and cached for a day: each entry has the package's fixed download links on Microsoft's content servers and its MD5.
//! Their sizes aren't in the list; a download asks the server.
use serde::Deserialize;
use std::path::PathBuf;
use std::time::Duration;

/// Where the GDK list is read from, in order (the second is a mirror of the first).
const GDK_LIST_URLS: [&str; 2] = [
    "https://raw.githubusercontent.com/LiteLDev/minecraft-windows-gdk-version-db/refs/heads/main/historical_versions.json",
    "https://raw.gitcode.com/dreamguxiang/minecraft-windows-gdk-version-db/raw/main/historical_versions.json",
];
/// A cached GDK list younger than this is used without asking the internet.
const GDK_CACHE_AGE: Duration = Duration::from_secs(24 * 3600);

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum PackageType {
    /// An .appx from Microsoft's update service (UWP builds, up to 1.21.120.20).
    #[default]
    Uwp,
    /// An encrypted .msixvc from Microsoft's content servers (GDK builds, 1.21.120 onwards).
    Gdk,
}

impl PackageType {
    pub fn name(self) -> &'static str {
        match self {
            PackageType::Uwp => "UWP",
            PackageType::Gdk => "GDK",
        }
    }
}

const DATA: &str = include_str!("../data/versions.json");

#[derive(Deserialize, Clone, Debug)]
pub struct Version {
    /// "1.21.114.1"
    pub version: String,
    #[serde(default)]
    pub package_type: PackageType,
    /// UWP only: the Windows Update update ID.
    #[serde(default)]
    pub update_id: String,
    pub preview: bool,
    /// Microsoft's file name, "Microsoft.MinecraftUWP_1.21.11401.0_x64__8wekyb3d8bbwe.Appx"
    pub package: String,
    /// Bytes; 0 when not known yet (GDK packages: the server says when the download starts).
    pub size: u64,
    /// UWP only: lower-case hex SHA-1 of the package, as Microsoft's update service gives it.
    #[serde(default)]
    pub sha1: String,
    /// GDK only: lower-case hex MD5 of the package, from the GDK list.
    #[serde(default)]
    pub md5: String,
    /// GDK only: the package's download links, one per content server.
    #[serde(default)]
    pub urls: Vec<String>,
    /// UWP: when Microsoft published the file. GDK: when the GDK list first saw it (about its release day). Unix
    /// seconds; 0 when not known.
    pub date: u64,
}

impl Version {
    pub fn kind(&self) -> &'static str {
        if self.preview { "Preview" } else { "Release" }
    }

    pub fn is_gdk(&self) -> bool {
        self.package_type == PackageType::Gdk
    }

    /// The name the download is saved under: "Minecraft-UWP-1.21.114.1-x64.appx",
    /// "Minecraft-GDK-Preview-1.21.120.21-x64.msixvc".
    pub fn file_name(&self) -> String {
        let kind = if self.preview { "Preview-" } else { "" };
        match self.package_type {
            PackageType::Uwp => format!("Minecraft-UWP-{kind}{}-x64.appx", self.version),
            PackageType::Gdk => format!("Minecraft-GDK-{kind}{}-x64.msixvc", self.version),
        }
    }

    fn numbers(&self) -> Vec<u64> {
        numbers(&self.version)
    }
}

fn numbers(v: &str) -> Vec<u64> {
    v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// "1.21.120.04" -> "1.21.120.4": each number without its leading zeros, as the UWP versions are written.
pub fn normalise(v: &str) -> Option<String> {
    let parts: Vec<u64> = v.trim().split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    Some(parts.iter().map(u64::to_string).collect::<Vec<_>>().join("."))
}

fn sort(v: &mut [Version]) {
    // newest first; a GDK build before a UWP one with the same number
    v.sort_by_key(|x| (std::cmp::Reverse(x.numbers()), x.package_type != PackageType::Gdk));
}

/// The bundled UWP versions, newest first.
pub fn uwp() -> Vec<Version> {
    let mut v: Vec<Version> = serde_json::from_str(DATA).expect("bundled versions.json");
    sort(&mut v);
    v
}

/// Both lists together, newest first.
pub fn merge(mut a: Vec<Version>, b: Vec<Version>) -> Vec<Version> {
    a.extend(b);
    sort(&mut a);
    a
}

#[derive(Deserialize)]
struct GdkList {
    #[serde(default, rename = "releaseVersions")]
    releases: Vec<GdkEntry>,
    #[serde(default, rename = "previewVersions")]
    previews: Vec<GdkEntry>,
}

#[derive(Deserialize)]
struct GdkEntry {
    /// "Release 1.21.120.04", "Preview 1.21.120.21"
    version: String,
    #[serde(default)]
    urls: Vec<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    timestamp: u64,
    #[serde(default)]
    md5: Option<String>,
}

/// The GDK versions in a list (its JSON text), newest first. Entries without a usable version, link or MD5 are left
/// out: a download couldn't be checked without the MD5.
pub fn parse_gdk(text: &str) -> Result<Vec<Version>, String> {
    let list: GdkList = serde_json::from_str(text).map_err(|e| format!("the GDK version list is damaged: {e}"))?;
    let mut out: Vec<Version> = Vec::new();
    for (entries, preview) in [(list.releases, false), (list.previews, true)] {
        for e in entries {
            let name = e.version.trim();
            let number = name.rsplit(' ').next().unwrap_or(name);
            let Some(version) = normalise(number) else { continue };
            let urls: Vec<String> = e
                .urls
                .iter()
                .chain(e.url.iter())
                .map(|u| u.trim().trim_matches('`').trim().to_string())
                .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
                .collect();
            let md5 = e.md5.unwrap_or_default().trim().to_ascii_lowercase();
            if urls.is_empty() || md5.len() != 32 || !md5.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            if out.iter().any(|o| o.version == version && o.preview == preview) {
                continue;
            }
            let package = urls[0].rsplit('/').next().unwrap_or_default().to_string();
            out.push(Version {
                version,
                package_type: PackageType::Gdk,
                update_id: String::new(),
                preview,
                package,
                size: 0,
                sha1: String::new(),
                md5,
                urls,
                date: e.timestamp,
            });
        }
    }
    sort(&mut out);
    Ok(out)
}

fn cache_file() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| {
        std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp")).join(".cache")
    });
    base.join("bedrock-downloader").join("gdk-versions.json")
}

/// The GDK versions, newest first: from the cache when it is less than a day old, otherwise from the internet (the
/// list, then its mirror), falling back to an older cache when both fail.
pub fn gdk() -> Result<Vec<Version>, String> {
    let cache = cache_file();
    let cached = std::fs::read_to_string(&cache).ok().and_then(|t| parse_gdk(&t).ok().map(|v| (t, v)));
    let fresh = std::fs::metadata(&cache)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .map(|age| age < GDK_CACHE_AGE)
        .unwrap_or(false);
    if let (true, Some((_, v))) = (fresh, &cached) {
        return Ok(v.clone());
    }
    let mut why = String::new();
    for url in GDK_LIST_URLS {
        let text = crate::net::agent()
            .get(url)
            .timeout(Duration::from_secs(12))
            .set("Accept", "application/json")
            .set("Cache-Control", "no-cache")
            .call()
            .map_err(|e| e.to_string())
            .and_then(|r| r.into_string().map_err(|e| e.to_string()));
        match text.and_then(|t| parse_gdk(&t).map(|v| (t, v))) {
            Ok((t, v)) if !v.is_empty() => {
                if let Some(dir) = cache.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let tmp = cache.with_extension("json.tmp");
                if std::fs::write(&tmp, t).is_ok() {
                    let _ = std::fs::rename(&tmp, &cache);
                }
                return Ok(v);
            }
            Ok(_) => why = "the GDK version list is empty".into(),
            Err(e) => why = e,
        }
    }
    match cached {
        Some((_, v)) => Ok(v),
        None => Err(format!("couldn't get the list of GDK versions: {why}")),
    }
}

/// The newest release and the newest preview of each series (1.21, 1.20, … 0.14) and package type, from a list that
/// is newest first.
pub fn latest_per_series(versions: &[Version]) -> Vec<Version> {
    let mut seen = std::collections::HashSet::new();
    versions
        .iter()
        .filter(|v| seen.insert((v.numbers().into_iter().take(2).collect::<Vec<_>>(), v.preview, v.package_type)))
        .cloned()
        .collect()
}

/// The version a user asked for: "latest" (the newest release of either type), "latest-preview", "latest-uwp",
/// "latest-gdk" (and "latest-uwp-preview", "latest-gdk-preview"), an exact version ("1.21.114.1", leading zeros
/// allowed: "1.21.114.01"), or a prefix ("1.21.114", "1.19"), which picks the newest release that starts with it.
pub fn find<'a>(versions: &'a [Version], wanted: &str) -> Option<&'a Version> {
    let wanted = wanted.trim().trim_start_matches('v');
    let latest = |preview: bool, t: Option<PackageType>| {
        versions.iter().find(|v| v.preview == preview && t.map(|t| v.package_type == t).unwrap_or(true))
    };
    match wanted {
        "latest" => return latest(false, None),
        "latest-preview" | "preview" => return latest(true, None),
        "latest-uwp" => return latest(false, Some(PackageType::Uwp)),
        "latest-gdk" => return latest(false, Some(PackageType::Gdk)),
        "latest-uwp-preview" => return latest(true, Some(PackageType::Uwp)),
        "latest-gdk-preview" => return latest(true, Some(PackageType::Gdk)),
        _ => {}
    }
    let w = numbers(wanted);
    if w.is_empty() || wanted.split('.').any(|p| p.parse::<u64>().is_err()) {
        return None;
    }
    versions
        .iter()
        .find(|v| v.numbers() == w)
        .or_else(|| versions.iter().filter(|v| !v.preview).find(|v| v.numbers().starts_with(&w)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_data() {
        let v = uwp();
        assert!(v.len() > 100);
        for x in &v {
            assert_eq!(x.sha1.len(), 40, "{}", x.version);
            assert_eq!(x.update_id.len(), 36, "{}", x.version);
            assert!(x.size > 0 && x.date > 0, "{}", x.version);
        }
        let mut names: Vec<_> = v.iter().map(|x| x.version.clone()).collect();
        names.dedup();
        assert_eq!(names.len(), v.len());
    }

    #[test]
    fn latest_of_each_series() {
        let latest = latest_per_series(&uwp());
        let releases: Vec<&str> = latest.iter().filter(|v| !v.preview).map(|v| v.version.as_str()).collect();
        assert_eq!(releases[..3], ["1.21.114.1", "1.20.81.1", "1.19.83.1"]);
        assert_eq!(releases.last(), Some(&"0.14.2.1"));
        assert_eq!(latest.iter().filter(|v| v.preview).map(|v| v.version.as_str()).collect::<Vec<_>>(), ["1.21.120.20"]);
    }

    #[test]
    fn finding() {
        let v = uwp();
        assert!(!find(&v, "latest").unwrap().preview);
        assert!(find(&v, "latest-preview").unwrap().preview);
        assert_eq!(find(&v, "1.21.114.01").unwrap().version, "1.21.114.1");
        assert_eq!(find(&v, "1.16.221").unwrap().version, "1.16.221.1");
        assert_eq!(find(&v, "1.19").unwrap().version, "1.19.83.1");
        assert!(find(&v, "9.9").is_none());
        assert!(find(&v, "abc").is_none());
        assert_eq!(find(&v, "1.21.114.1").unwrap().file_name(), "Minecraft-UWP-1.21.114.1-x64.appx");
    }

    const SAMPLE: &str = r#"{
        "file_version": 1,
        "releaseVersions": [
            {"version": "Release 1.22.3.04", "urls": [" `http://a.example/x/Pkg_1.22.304.0_x64.msixvc` ", "http://b.example/x/Pkg_1.22.304.0_x64.msixvc"],
             "timestamp": 1700000000, "md5": "00112233445566778899AABBCCDDEEFF"},
            {"version": "Release 1.22.10.01", "url": "http://a.example/y/Pkg_1.22.1001.0_x64.msixvc", "timestamp": 1700100000,
             "md5": "ffeeddccbbaa99887766554433221100"},
            {"version": "Release 1.22.11.01", "urls": ["http://a.example/z.msixvc"], "timestamp": 1700200000},
            {"version": "Release nonsense", "urls": ["http://a.example/w.msixvc"], "md5": "ffeeddccbbaa99887766554433221100"}
        ],
        "previewVersions": [
            {"version": "Preview 1.22.20.20", "urls": ["http://c.example/p.msixvc"], "timestamp": 1700300000,
             "md5": "0123456789abcdef0123456789ABCDEF"}
        ]
    }"#;

    #[test]
    fn normalising() {
        assert_eq!(normalise("1.21.120.04").as_deref(), Some("1.21.120.4"));
        assert_eq!(normalise("1.26.70.03").as_deref(), Some("1.26.70.3"));
        assert_eq!(normalise("1.27.0.22").as_deref(), Some("1.27.0.22"));
        assert_eq!(normalise("1.x.0"), None);
    }

    #[test]
    fn gdk_list() {
        let v = parse_gdk(SAMPLE).unwrap();
        // newest first by number; the entry without an MD5 and the one without a version are left out
        let names: Vec<(&str, bool)> = v.iter().map(|x| (x.version.as_str(), x.preview)).collect();
        assert_eq!(names, [("1.22.20.20", true), ("1.22.10.1", false), ("1.22.3.4", false)]);
        let r = &v[2];
        assert!(r.is_gdk() && !r.preview);
        assert_eq!(r.md5, "00112233445566778899aabbccddeeff");
        assert_eq!(r.urls, ["http://a.example/x/Pkg_1.22.304.0_x64.msixvc", "http://b.example/x/Pkg_1.22.304.0_x64.msixvc"]);
        assert_eq!(r.package, "Pkg_1.22.304.0_x64.msixvc");
        assert_eq!((r.size, r.date), (0, 1700000000));
        assert_eq!(v[1].urls, ["http://a.example/y/Pkg_1.22.1001.0_x64.msixvc"]);
        assert!(parse_gdk("not json").is_err());
    }

    #[test]
    fn gdk_names_and_finding() {
        let gdk = parse_gdk(SAMPLE).unwrap();
        assert_eq!(gdk[2].file_name(), "Minecraft-GDK-1.22.3.4-x64.msixvc");
        assert_eq!(gdk[0].file_name(), "Minecraft-GDK-Preview-1.22.20.20-x64.msixvc");
        let all = merge(uwp(), gdk);
        assert_eq!(find(&all, "latest").unwrap().version, "1.22.10.1");
        assert_eq!(find(&all, "latest-gdk").unwrap().version, "1.22.10.1");
        assert_eq!(find(&all, "latest-uwp").unwrap().version, "1.21.114.1");
        assert_eq!(find(&all, "latest-preview").unwrap().version, "1.22.20.20");
        assert_eq!(find(&all, "latest-uwp-preview").unwrap().version, "1.21.120.20");
        assert_eq!(find(&all, "1.22.3.04").unwrap().file_name(), "Minecraft-GDK-1.22.3.4-x64.msixvc");
        let latest = latest_per_series(&all);
        assert!(latest.iter().any(|v| v.version == "1.21.114.1"));
        assert!(latest.iter().any(|v| v.version == "1.22.10.1"));
    }
}
