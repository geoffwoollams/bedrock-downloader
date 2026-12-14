//! Downloading a package into a `.part` file that a later attempt carries on from, checked before it gets its real
//! name. UWP: a fresh link from Microsoft's update service, checked against the bundled SHA-1. GDK: the first of the
//! package's content servers that answers, checked against the MD5 from the GDK list.
use crate::catalog::Version;
use crate::{fe3, net};
use md5::Md5;
use sha1::{Digest, Sha1};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Linking,
    Downloading,
    Checking,
}

/// The user's downloads folder: XDG_DOWNLOAD_DIR from ~/.config/user-dirs.dirs, else ~/Downloads.
pub fn downloads_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"));
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
    if let Ok(text) = std::fs::read_to_string(config.join("user-dirs.dirs")) {
        if let Some(dir) = parse_user_dirs(&text, &home) {
            return dir;
        }
    }
    home.join("Downloads")
}

fn parse_user_dirs(text: &str, home: &Path) -> Option<PathBuf> {
    let line = text.lines().map(str::trim).find(|l| l.starts_with("XDG_DOWNLOAD_DIR="))?;
    let value = line["XDG_DOWNLOAD_DIR=".len()..].trim_matches('"');
    let dir = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None if value.starts_with('/') => PathBuf::from(value),
        None => return None,
    };
    (dir != *home).then_some(dir)
}

pub fn target(v: &Version, dir: &Path) -> PathBuf {
    dir.join(v.file_name())
}

fn part_path(dest: &Path) -> PathBuf {
    let mut s = dest.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

/// Already downloaded (judged by its size, which is quick; the SHA-1 or MD5 was checked when it was saved). A GDK
/// package's size isn't known before its download, but it only gets its name once its MD5 matched.
pub fn is_downloaded(v: &Version, dir: &Path) -> bool {
    std::fs::metadata(target(v, dir)).map(|m| m.is_file() && (m.len() == v.size || (v.size == 0 && m.len() > 0))).unwrap_or(false)
}

/// Bytes of an unfinished download that a new attempt would carry on from.
pub fn partial(v: &Version, dir: &Path) -> u64 {
    std::fs::metadata(part_path(&target(v, dir))).map(|m| m.len()).unwrap_or(0)
}

pub fn sha1_file(path: &Path, cancel: &AtomicBool, progress: impl FnMut(u64)) -> Result<String, String> {
    hash_file::<Sha1>(path, cancel, progress)
}

pub fn md5_file(path: &Path, cancel: &AtomicBool, progress: impl FnMut(u64)) -> Result<String, String> {
    hash_file::<Md5>(path, cancel, progress)
}

/// Lower-case hex digest of a file.
fn hash_file<D: Digest>(path: &Path, cancel: &AtomicBool, mut progress: impl FnMut(u64)) -> Result<String, String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut h = D::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut done = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        done += n as u64;
        progress(done);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Download `v` into `dir`. `report(stage, done, total)` is called often; `cancel` stops it, keeping the part
/// downloaded so far for next time. Returns the saved file.
pub fn download(
    v: &Version,
    dir: &Path,
    cancel: &AtomicBool,
    mut report: impl FnMut(Stage, u64, u64),
) -> Result<PathBuf, String> {
    let dest = target(v, dir);
    if is_downloaded(v, dir) {
        return Ok(dest);
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let part = part_path(&dest);

    report(Stage::Linking, 0, v.size);
    // the links to try, in order, and the package's size
    let (urls, size) = if v.is_gdk() {
        let servers = gdk_servers(v, cancel)?;
        let size = servers[0].1;
        (servers.into_iter().filter(|s| s.1 == size).map(|s| s.0).collect::<Vec<_>>(), size)
    } else {
        (vec![fe3::download_url(&v.update_id, &v.sha1)?], v.size)
    };
    if std::fs::metadata(&part).map(|m| m.len() > size).unwrap_or(false) {
        let _ = std::fs::remove_file(&part);
    }

    let mut failures = 0;
    let mut server = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        let have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        if have == size {
            break;
        }
        match fetch(&urls[server], &part, have, size, cancel, &mut report) {
            Ok(()) => failures = 0,
            Err(Fetch::Fatal(e)) => return Err(e),
            Err(Fetch::Gone(_)) if server + 1 < urls.len() => server += 1,
            Err(Fetch::Gone(code)) if v.is_gdk() => {
                return Err(format!("Microsoft's content servers no longer have this package (HTTP {code})"))
            }
            Err(Fetch::Gone(_)) => return Err("the download link expired; start the download again".into()),
            Err(Fetch::Retry(e)) => {
                failures += 1;
                if failures > 5 {
                    return Err(format!("download interrupted: {e}"));
                }
                // a GDK package has other servers: try the next one
                if urls.len() > 1 {
                    server = (server + 1) % urls.len();
                }
                std::thread::sleep(std::time::Duration::from_secs(2 * failures));
            }
        }
    }

    report(Stage::Checking, 0, size);
    let (got, want, algo) = if v.is_gdk() {
        (md5_file(&part, cancel, |d| report(Stage::Checking, d, size))?, &v.md5, "MD5")
    } else {
        (sha1_file(&part, cancel, |d| report(Stage::Checking, d, size))?, &v.sha1, "SHA-1")
    };
    if !got.eq_ignore_ascii_case(want) {
        let _ = std::fs::remove_file(&part);
        return Err(format!("the download is damaged ({algo} {got}, expected {want}); it was removed, try again"));
    }
    std::fs::rename(&part, &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    Ok(dest)
}

/// The content servers that have a GDK package, each with the size it gives, in the list's order (the first one that
/// answered first). Asked with HEAD, a few seconds each.
fn gdk_servers(v: &Version, cancel: &AtomicBool) -> Result<Vec<(String, u64)>, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(7))
        .timeout(std::time::Duration::from_secs(10))
        .user_agent(net::USER_AGENT)
        .try_proxy_from_env(true)
        .build();
    let mut found = Vec::new();
    let mut why = String::from("no download links");
    for url in &v.urls {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        match agent.head(url).call() {
            Ok(r) if (200..400).contains(&r.status()) => {
                match r.header("Content-Length").and_then(|l| l.trim().parse::<u64>().ok()).filter(|&n| n > 0) {
                    Some(n) => found.push((url.clone(), n)),
                    None => why = "the server didn't give the package's size".into(),
                }
            }
            Ok(r) => why = format!("HTTP {}", r.status()),
            Err(ureq::Error::Status(code, _)) => why = format!("HTTP {code}"),
            Err(e) => why = e.to_string(),
        }
        // three that answer are plenty: one to download from, two in reserve
        if found.len() >= 3 {
            break;
        }
    }
    if found.is_empty() {
        return Err(format!("none of Microsoft's content servers has this package ({why})"));
    }
    Ok(found)
}

enum Fetch {
    Retry(String),
    Fatal(String),
    /// The server doesn't have it (any more): HTTP 403, 404 or 410.
    Gone(u16),
}

fn fetch(
    url: &str,
    part: &Path,
    have: u64,
    total: u64,
    cancel: &AtomicBool,
    report: &mut impl FnMut(Stage, u64, u64),
) -> Result<(), Fetch> {
    let mut req = net::agent().get(url);
    if have > 0 {
        req = req.set("Range", &format!("bytes={have}-"));
    }
    let resp = match req.call() {
        Ok(r) => r,
        Err(ureq::Error::Status(code @ (403 | 404 | 410), _)) => return Err(Fetch::Gone(code)),
        Err(ureq::Error::Status(code, _)) if code >= 500 => return Err(Fetch::Retry(format!("HTTP {code}"))),
        Err(ureq::Error::Status(code, _)) => return Err(Fetch::Fatal(format!("Microsoft's server answered HTTP {code}"))),
        Err(e) => return Err(Fetch::Retry(e.to_string())),
    };
    let resumed = resp.status() == 206;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(part)
        .map_err(|e| Fetch::Fatal(format!("{}: {e}", part.display())))?;
    let mut done = if resumed { have } else { 0 };
    file.set_len(done).map_err(|e| Fetch::Fatal(e.to_string()))?;
    file.seek(std::io::SeekFrom::Start(done)).map_err(|e| Fetch::Fatal(e.to_string()))?;
    let mut reader = resp.into_reader();
    let mut buf = vec![0u8; 1 << 16];
    let mut last = std::time::Instant::now();
    report(Stage::Downloading, done, total);
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = file.flush();
            return Err(Fetch::Fatal("Cancelled".into()));
        }
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                let _ = file.flush();
                return Err(Fetch::Retry(e.to_string()));
            }
        };
        if done + n as u64 > total {
            drop(file);
            let _ = std::fs::remove_file(part);
            return Err(Fetch::Fatal("the server sent more than the package's size".into()));
        }
        file.write_all(&buf[..n]).map_err(|e| Fetch::Fatal(format!("couldn't write {}: {e}", part.display())))?;
        done += n as u64;
        if last.elapsed().as_millis() >= 100 {
            report(Stage::Downloading, done, total);
            last = std::time::Instant::now();
        }
    }
    file.flush().map_err(|e| Fetch::Fatal(e.to_string()))?;
    report(Stage::Downloading, done, total);
    if done < total {
        return Err(Fetch::Retry("the connection closed early".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_dirs() {
        let home = Path::new("/home/u");
        assert_eq!(parse_user_dirs("XDG_DOWNLOAD_DIR=\"$HOME/Téléchargements\"\n", home), Some(home.join("Téléchargements")));
        assert_eq!(parse_user_dirs("XDG_DOWNLOAD_DIR=\"/data/dl\"", home), Some(PathBuf::from("/data/dl")));
        assert_eq!(parse_user_dirs("XDG_DOWNLOAD_DIR=\"$HOME/\"", home), None);
        assert_eq!(parse_user_dirs("XDG_MUSIC_DIR=\"$HOME/Music\"", home), None);
    }

    #[test]
    fn hashing() {
        let dir = std::env::temp_dir().join(format!("bud-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("x");
        std::fs::write(&f, b"abc").unwrap();
        let h = sha1_file(&f, &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!(h, "a9993e364706816aba3e25717850c26c9cd0d89d");
        let h = md5_file(&f, &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!(h, "900150983cd24fb0d6963f7d28e17f72");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
