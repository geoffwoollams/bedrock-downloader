//! Bedrock Downloader: downloads Minecraft Bedrock's UWP packages (.appx) from Microsoft's update service, and its
//! GDK packages (.msixvc, encrypted) from Microsoft's content servers.
mod catalog;
mod desktop;
mod download;
mod fe3;
mod icon;
mod launcher;
mod net;
mod ui;
mod update;
mod util;

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

const HELP: &str = "\
Bedrock Downloader: Minecraft Bedrock UWP and GDK packages, straight from Microsoft

Usage:
  bedrock-downloader                       open the window
  bedrock-downloader --list                list the versions
                         [--preview | --release]   previews only, releases only
                         [--gdk | --uwp]           GDK (.msixvc) or UWP (.appx) packages only
  bedrock-downloader --download VERSION    download a version into the downloads folder
                         [--gdk | --uwp]           pick VERSION among GDK or UWP packages only
                         [--dir DIR]               ... or into DIR
  bedrock-downloader --update              update this program from GitHub
  bedrock-downloader --version | --help

VERSION is a version from --list (1.21.114.1), a prefix that picks the newest release starting with it (1.21.114,
1.19), or latest (the newest release, GDK or UWP), latest-preview, latest-gdk, latest-uwp, latest-gdk-preview or
latest-uwp-preview. Interrupted downloads carry on from where they stopped.

GDK packages are encrypted, as Microsoft ships them: they can't be unpacked or installed without the owner's
licence. To play a GDK version with Pogue, install it on Windows, disconnect the network, start it once, then
export it with gdk-export.ps1 (in this program's repository) and add the zip to Pogue. Step by step:
https://github.com/geoffwoollams/bedrock-downloader#playing-a-gdk-version
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        None => {
            desktop::ensure_entry();
            match ui::run() {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("couldn't open the window: {e}");
                    1
                }
            }
        }
        Some("--help" | "-h") => {
            print!("{HELP}");
            0
        }
        Some("--version" | "-V") => {
            println!("bedrock-downloader {}", update::VERSION);
            0
        }
        Some("--list" | "-l") => list(&args[1..]),
        Some("--download" | "-d") => download_cli(&args[1..]),
        Some("--update") => update_cli(),
        Some("--write-icon") => match args.get(1) {
            Some(p) => std::fs::write(p, icon::png()).map(|_| 0).unwrap_or_else(|e| {
                eprintln!("error: {p}: {e}");
                1
            }),
            None => 2,
        },
        Some(other) => {
            eprintln!("unknown option: {other}\n\n{HELP}");
            2
        }
    };
    std::process::exit(code);
}

/// The versions for the command line: the bundled UWP ones and, unless only UWP ones are wanted, the GDK ones (a
/// warning when their list can't be had).
fn versions(types: (bool, bool)) -> Vec<catalog::Version> {
    let (only_gdk, only_uwp) = types;
    let uwp = if only_gdk { Vec::new() } else { catalog::uwp() };
    let gdk = if only_uwp {
        Vec::new()
    } else {
        catalog::gdk().unwrap_or_else(|e| {
            eprintln!("warning: {e}");
            Vec::new()
        })
    };
    catalog::merge(uwp, gdk)
}

fn list(args: &[String]) -> i32 {
    let has = |f: &str| args.iter().any(|a| a == f);
    for a in args {
        if !["--preview", "--release", "--gdk", "--uwp"].contains(&a.as_str()) {
            eprintln!("error: unexpected argument {a}");
            return 2;
        }
    }
    let (only_preview, only_release) = (has("--preview"), has("--release"));
    let dir = download::downloads_dir();
    // written with writeln so that a closed pipe (`| head`) ends the list quietly
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{:<14} {:<5} {:<8} {:<11} {:>8}", "VERSION", "TYPE", "KIND", "DATE", "SIZE").is_err() {
        return 0;
    }
    for v in versions((has("--gdk"), has("--uwp"))) {
        if (only_preview && !v.preview) || (only_release && v.preview) {
            continue;
        }
        let mark = if download::is_downloaded(&v, &dir) { "  downloaded" } else { "" };
        let date = if v.date > 0 { util::date(v.date) } else { "-".into() };
        let size = if v.size > 0 { util::size(v.size) } else { "-".into() };
        if writeln!(out, "{:<14} {:<5} {:<8} {:<11} {:>8}{mark}", v.version, v.package_type.name(), v.kind(), date, size).is_err() {
            break;
        }
    }
    0
}

fn download_cli(args: &[String]) -> i32 {
    let mut wanted = None;
    let mut dir = download::downloads_dir();
    let mut types = (false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--gdk" => types.0 = true,
            "--uwp" => types.1 = true,
            "--dir" => match it.next() {
                Some(d) => dir = PathBuf::from(d),
                None => {
                    eprintln!("error: --dir needs a folder");
                    return 2;
                }
            },
            v if wanted.is_none() => wanted = Some(v.to_string()),
            other => {
                eprintln!("error: unexpected argument {other}");
                return 2;
            }
        }
    }
    let Some(wanted) = wanted else {
        eprintln!("error: --download needs a version (see --list)");
        return 2;
    };
    let versions = versions(types);
    let Some(v) = catalog::find(&versions, &wanted) else {
        eprintln!("error: no version {wanted} (see --list)");
        return 1;
    };
    let size = if v.size > 0 { util::size(v.size) } else { "size not known yet".into() };
    eprintln!("Minecraft {} {} {} ({size})", v.package_type.name(), v.kind(), v.version);
    if v.is_gdk() {
        eprintln!("note: GDK packages are encrypted; see --help");
    }
    if download::is_downloaded(v, &dir) {
        println!("{}", download::target(v, &dir).display());
        eprintln!("already downloaded");
        return 0;
    }
    let tty = unsafe { libc::isatty(2) == 1 };
    let mut last = (download::Stage::Linking, 0u64);
    let start = std::time::Instant::now();
    let report = |stage: download::Stage, done: u64, total: u64| {
        let pct = done * 100 / total.max(1);
        let label = match stage {
            download::Stage::Linking if v.is_gdk() => "Finding a server",
            download::Stage::Linking => "Asking Microsoft for the link",
            download::Stage::Downloading => "Downloading",
            download::Stage::Checking => "Checking",
        };
        if tty {
            eprint!("\r\x1b[K{label} {pct}%  {} of {}", util::size(done), util::size(total));
            let _ = std::io::stderr().flush();
        } else if stage != last.0 || pct / 10 != last.1 / 10 {
            eprintln!("{label} {pct}%");
        }
        last = (stage, pct);
    };
    let r = download::download(v, &dir, &AtomicBool::new(false), report);
    if tty {
        eprintln!();
    }
    match r {
        Ok(p) => {
            eprintln!("done in {}", util::duration(start.elapsed().as_secs()));
            println!("{}", p.display());
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

fn update_cli() -> i32 {
    if update::dev_build() {
        eprintln!("this is a development build: it isn't updated");
        return 1;
    }
    match update::check() {
        Ok(None) => {
            println!("bedrock-downloader {} is the newest version", update::VERSION);
            0
        }
        Ok(Some(r)) => {
            eprintln!("updating to {}", r.tag_name);
            match update::apply(&r, |_| {}) {
                Ok(p) => {
                    println!("updated {}", p.display());
                    0
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    1
                }
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}
