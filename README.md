<p align="center"><img src="docs/icon.png" width="128" alt=""></p>

<h1 align="center">Bedrock Downloader</h1>

A small **Linux-native** app that downloads the **UWP packages (`.appx`) and GDK packages (`.msixvc`) of Minecraft:
Bedrock Edition for Windows**, straight from Microsoft's servers. It is written in Rust and inspired by
[Riyoway/BedrockDownloader](https://github.com/Riyoway/BedrockDownloader), a Windows app; this one does the same
download for Linux.

<p align="center"><img src="docs/screenshot.png" alt="Bedrock Downloader listing Minecraft GDK and UWP versions, each with its release date, size and a Download button"></p>

Use the packages with [Pogue](https://github.com/geoffwoollams/pogue) and
[wine-pogue](https://github.com/geoffwoollams/wine-pogue) to play them on Linux.

- **One file, no installer.** Download `bedrock-downloader-x86_64` from the
  [releases](https://github.com/geoffwoollams/bedrock-downloader/releases), make it executable and run it. It runs on
  any x86-64 distribution with glibc 2.29 or later.
- **Every UWP build**: 144 releases from 0.14.0.1 (2016) to 1.21.114.1 (2025), and the 1.21.120.20 preview, each with
  its release date and size. Search them: each is marked Release or Preview (P or R in a narrow window). Beta builds
  aren't included: Microsoft only hands those to a signed-in Microsoft account.
- **GDK versions too**: every GDK release and preview since Minecraft moved to GDK packages (1.21.120 onwards), marked
  **GDK** in the list. Show both types or only one with the **All / GDK / UWP** buttons. GDK packages are **encrypted**, as
  Microsoft ships them: they can't be unpacked or installed without the licence of an account that owns the game, so
  the app only downloads them, as `Minecraft-GDK-1.26.70.3-x64.msixvc` (previews: `Minecraft-GDK-Preview-…`). To play
  one with Pogue, install it on a Windows PC and export it: see [Playing a GDK version](#playing-a-gdk-version). Their
  size shows once a download starts, and their date is when the GDK version list first saw them, about their release
  day.
- **Latest per series**: ticked at the start, it lists only the newest release and the newest preview of each series
  (1.21, 1.20, 1.19 … 0.14). Untick it to see every build.
- **Downloads into your Downloads folder** (`~/Downloads`, or wherever your desktop's `XDG_DOWNLOAD_DIR` points), as
  `Minecraft-UWP-1.21.114.1-x64.appx`. Each download is checked before it gets its name (UWP: against Microsoft's
  SHA-1 for the package; GDK: against the MD5 in the GDK version list), and shows its speed and the time left. An
  interrupted or cancelled download carries on from where it stopped. Versions already in the folder are marked
  **Downloaded**: click it to see the file in its folder.
- **Queue downloads**: click Download on more versions while one is downloading and they wait their turn (click a
  **Queued** button to take it out again). **Skip** moves on to the next one, **Cancel all** stops and empties the queue.
- **Open in Pogue**: when [Pogue](https://github.com/geoffwoollams/pogue) (formerly UWP Launcher) is installed, a finished
  UWP download can be handed straight to it to install.
- **Updates itself**: when a newer release is on GitHub, the window offers to update and restart.
- **Light and dark**: it follows the desktop.
- **Nothing in your menu.** So that Wayland desktops show its icon on the window, it keeps a hidden entry
  (`~/.local/share/applications/bedrock-downloader.desktop`, which isn't listed in the applications menu) and its
  icon (`~/.local/share/icons/hicolor/256x256/apps/bedrock-downloader.png`). Delete both to remove every trace.

## Playing a GDK version

A GDK package (`.msixvc`) is encrypted for the account that owns the game, so Pogue can't install it directly. Instead,
install it once on a Windows PC where you're signed in to that account, and copy the installed game out with
[`gdk-export.ps1`](scripts/gdk-export.ps1), a PowerShell script in this repository. Windows decrypts the files as the
script copies them.

1. **Download the version** with Bedrock Downloader and copy the `.msixvc` file to the Windows PC.
2. **Install it.** In PowerShell: `Add-AppxPackage -Path Minecraft-GDK-1.21.120.4-x64.msixvc`. Only one version of
   Minecraft can be installed at a time, so this replaces any other.
3. **Disconnect the network** (unplug the cable or turn Wi-Fi off). Online, the Xbox app updates the game to the
   newest version as soon as it starts, before you can copy the one you installed.
4. **Start the game once**, still offline, and close it when it reaches the title screen. That sets up its licence on
   this PC.
5. **Export it**, still offline. Download
   [`gdk-export.ps1`](https://github.com/geoffwoollams/bedrock-downloader/raw/main/scripts/gdk-export.ps1) and in PowerShell
   (as administrator is safest) run:
   ```
   powershell -ExecutionPolicy Bypass -File gdk-export.ps1 -Zip
   ```
   It writes `C:\GDK-Export\Microsoft.MinecraftUWP_<version>.zip` (a preview:
   `Microsoft.MinecraftWindowsBeta_<version>.zip`; the script takes Minecraft Preview when it's the only one installed,
   or add `-Preview` when both are). Check that the version in its name is the one you
   installed: if it's newer, the game was updated before the export, so go back to step 2.
6. **Reconnect the network**, copy the zip to Linux and add it in Pogue, which installs it as a GDK game.

To keep several versions, export each one before installing the next. A copy of the game's folder made with Explorer,
or read from Linux, stays encrypted and won't start.

## How it works

The UWP version list is built in (`data/versions.json`): Minecraft for Windows moved from UWP to GDK packages in late
2025, so the list of UWP builds won't change and the app needs no list of them from the internet. Each entry has the
build's Windows Update **update ID**, and its file name, size, SHA-1 and date as Microsoft's servers gave them when the list was made
(`scripts/gather-versions.py`).

UWP packages have no fixed download links. To download one, the app asks Microsoft's Windows Update delivery service
(`fe3.delivery.mp.microsoft.com`) the same question the Microsoft Store asks, a `GetExtendedUpdateInfo2` SOAP request
for the update ID. Release and preview builds need no Microsoft account. The answer lists short-lived links to the
package and its block map, each with a SHA-1. The app takes the link whose SHA-1 is the package's, downloads it, and
checks the file against that SHA-1. That service's certificate comes from Microsoft's own root (Microsoft Root
Certificate Authority 2011), which Linux trust stores don't include, so the app carries that root and trusts it for
that one connection only.

GDK packages have fixed download links on Microsoft's content servers (`*.xboxlive.com`, plain HTTP), but Microsoft
publishes no list of them. The app reads a community-maintained list of GDK versions published on GitHub (each with its
links and MD5) when it starts, keeps it for a day in `~/.cache/bedrock-downloader/gdk-versions.json`, and uses that copy
when it is offline. To download one, it asks the content servers in turn for the file's size, downloads it from the
first that answers (moving to the next if one fails), and checks it against the MD5. No Microsoft account is used for
either type. A GDK package is an encrypted XVC container: the key to open it comes only with a licence, so it isn't
something this app (or Pogue) can install.

## Command line

```
bedrock-downloader                       open the window
bedrock-downloader --list                list the versions
                       [--preview | --release]   previews only, releases only
                       [--gdk | --uwp]           GDK (.msixvc) or UWP (.appx) packages only
bedrock-downloader --download VERSION    download a version into the downloads folder
                       [--gdk | --uwp]           pick VERSION among GDK or UWP packages only
                       [--dir DIR]               ... or into DIR
bedrock-downloader --update              update this program from GitHub
bedrock-downloader --version | --help
```

`--list` shows each version's type (GDK or UWP), kind, date and size (`-` for GDK packages, whose size is known once
their download starts). `VERSION` is one from `--list` (`1.21.114.1`), a prefix that picks the newest release starting
with it (`1.21.114`, `1.19`), or `latest` (the newest release, GDK or UWP), `latest-preview`, `latest-gdk`, `latest-uwp`,
`latest-gdk-preview` or `latest-uwp-preview`. The saved file's path is printed on standard output, progress on standard
error.

## Licence

GPL 3.0 or later ([LICENSE](LICENSE)).

One term is added under section 7(b) of the GPL 3: the attribution **"Based on bedrock-downloader by Geoff Woollams,
https://github.com/geoffwoollams/bedrock-downloader"** must be kept in every copy, modified version and work based on it. [NOTICE](NOTICE)
says where.

The request sent to Microsoft's update service (`src/fe3.rs`, `scripts/gather-versions.py`) is taken from
[Riyoway/BedrockDownloader](https://github.com/Riyoway/BedrockDownloader), Copyright (c) 2026 Riyoway, under the MIT
licence; its notice is in `src/fe3.rs`.

The Delta Block font in `fonts/` is public domain (CC0 1.0, [fonts/License.txt](fonts/License.txt)).

Bedrock Downloader isn't affiliated with or endorsed by Mojang or Microsoft. Minecraft is a trademark of Mojang
Synergies AB. The app contains no Microsoft or Mojang software or artwork: it downloads packages from Microsoft's own
servers, and it doesn't bypass licensing. You need to own Minecraft for Windows to play what you download.
