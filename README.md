<div align="center">

<img src="src/icon-512.png" alt="LAN Share logo" width="96" />

# LAN Share

**Share folders with every phone, tablet and computer on your home network.**
Run one small app on one computer; everything else just needs a web browser. No accounts, no cloud, nothing to install on your phone.

[![Latest release](https://img.shields.io/github/v/release/BharathMuppaneni571/LANShare?label=release&sort=semver&display_name=tag&cacheSeconds=300)](https://github.com/BharathMuppaneni571/LANShare/releases/latest)
[![Build](https://img.shields.io/github/actions/workflow/status/BharathMuppaneni571/LANShare/release.yml?branch=main&label=build)](https://github.com/BharathMuppaneni571/LANShare/actions)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-informational)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust-orange)
[![License: MIT](https://img.shields.io/badge/license-MIT-green)](LICENSE)

[Download](#download) · [Features](#features) · [Getting started](#getting-started) · [How to use it](#how-to-use-it) · [Tech specs](#tech-specs) · [Security](#security) · [Troubleshooting](#troubleshooting) · [Build from source](#build-from-source) · [License](#license) · [Credits](#third-party-software-and-licences)

<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/home-dark.webp">
  <img src="assets/screenshots/home-light.webp" alt="The LAN Share window: nearby devices, an upload in progress, shared folders, and a QR code for connecting a phone" width="900">
</picture>

</div>

---

## Screenshots

<table>
  <tr>
    <td width="50%" align="center">
      <picture><source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/photos-dark.webp"><img src="assets/screenshots/photos-light.webp" alt="A folder of photos, with details and actions for the picked one"></picture>
      <br><b>Files</b><br>Search, sort, view, send
    </td>
    <td width="50%" align="center">
      <picture><source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/movies-dark.webp"><img src="assets/screenshots/movies-light.webp" alt="A film library with posters"></picture>
      <br><b>Videos</b><br>Film folders become a library
    </td>
  </tr>
  <tr>
    <td align="center">
      <picture><source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/clipboard-dark.webp"><img src="assets/screenshots/clipboard-light.webp" alt="Notes and links from three devices"></picture>
      <br><b>Clipboard</b><br>Notes and links on every device
    </td>
    <td align="center">
      <picture><source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/settings-dark.webp"><img src="assets/screenshots/settings-light.webp" alt="Settings: PIN, approving devices, permissions, startup, TV and updates"></picture>
      <br><b>Settings</b><br>You decide who gets in and what they may do
    </td>
  </tr>
</table>

<sub>Taken on Linux, with sample files. The app window comes with releases after 0.1.0.</sub>

## Download

Every file is on the [latest release page](https://github.com/BharathMuppaneni571/LANShare/releases/latest).

| Platform | File | Notes |
| --- | --- | --- |
| **Windows** 10/11 (x64) | `lanshare-windows-x64.exe` | Portable single file, nothing to install |
| **Linux with a desktop** (x64): Ubuntu 22.04, Debian 12, Mint 21 or later | `lanshare-linux-x64.deb` | The app, in the applications menu |
| **Any other Linux** (x64) | [lanshare-linux-x64.tar.gz](https://github.com/BharathMuppaneni571/LANShare/releases/latest/download/lanshare-linux-x64.tar.gz) | One static program that runs on any distribution, without the app window |
| **macOS**, Apple silicon (M1 or later) | `lanshare-macos-apple-silicon.pkg` or [.tar.gz](https://github.com/BharathMuppaneni571/LANShare/releases/latest/download/lanshare-macos-apple-silicon.tar.gz) | The `.tar.gz` has no installer |
| **macOS**, Intel | `lanshare-macos-intel.pkg` or [.tar.gz](https://github.com/BharathMuppaneni571/LANShare/releases/latest/download/lanshare-macos-intel.tar.gz) | The `.tar.gz` has no installer |

[SHA256SUMS.txt](https://github.com/BharathMuppaneni571/LANShare/releases/latest/download/SHA256SUMS.txt) lists the checksums. All versions and release notes are on the [Releases page](https://github.com/BharathMuppaneni571/LANShare/releases).

> **Version 0.1.0** has the Windows program as `lanshare-windows-x64.zip`, and no `.deb` or `.pkg`. Unzip it and run `lanshare.exe`. The `.exe`, `.deb` and `.pkg` files come with releases after 0.1.0.

## Features

**An app on your computer**
- LAN Share opens in its own window: shared folders, files, clipboard, settings and the QR code for phones
- Drop files on a nearby device to send them, or on a folder to add them
- Shows who is watching, downloading or uploading right now, and lets you stop it
- Updates itself on Windows: it downloads the new version, checks it and restarts. On a Mac it opens the installer for you.
- Keeps sharing from the tray (the menu bar on a Mac) when you close the window, if you like
- Keeps the computer awake while someone watches or downloads, also with the screen off
- Light and dark, following your system or your own choice

**Browse and download**
- Share any number of folders; sort, filter, and switch between list and grid views
- Search by file name, and download a whole folder as a ZIP
- View photos, and play music and videos, right in the browser

**Video**
- Seeking, subtitles (`.srt` and `.vtt` files in the same folder), and "Continue watching" on each device
- With [FFmpeg](https://ffmpeg.org) installed: thumbnails, posters, and on-the-fly conversion of formats browsers can't play, such as MKV, AVI and HEVC

- Watch on TV: smart TVs find shared videos, music and photos by themselves, also those that a phone or laptop is sharing (DLNA; off by default)

**Send and receive**
- Upload from any device into the shared folders (off by default; never overwrites a file)
- Uploads to the computer carry on by themselves after a lost connection
- Share a folder or files *from* a phone or another computer, straight from its browser
- Send files to one nearby device, which accepts or declines
- A shared clipboard for text and links

**Network**
- QR code for connecting phones
- Detects a USB drive shared by your router over FTP, and can add other FTP servers
- Finds other computers running LAN Share on the same network
- Optional PIN lock, and optional approval of every new device

### Differences between systems

| | Windows | Linux | macOS |
| --- | :-: | :-: | :-: |
| Everything listed above | ✅ | ✅ | ✅ |
| App window | ✅ | `.deb` only | ✅ |
| Dropping files on a device to send them | ✅ | asks for the device after the drop | ✅ |
| Tray or menu bar icon | ✅ | where the desktop shows tray icons | ✅ |
| Updating from the app | ✅ | opens the download page | through the Mac's installer |

Without the app window, or with `--no-window`, LAN Share runs in the terminal and you manage it in a browser on the same computer, at `http://localhost:8080`. On Linux, **Add folder…** there needs `zenity`; without it, type the folder's path.

## Getting started

### Install

**Windows:** there is nothing to install: put the `.exe` where you want to keep it and run it. It isn't code-signed, so SmartScreen may warn you: choose **More info → Run anyway**. When the firewall asks, allow access on **private networks**, or other devices won't be able to connect.

**Debian, Ubuntu, Mint:** install the package, then start **LAN Share** from the applications menu. To remove it, run `sudo apt remove lanshare`.

```sh
sudo apt install ./lanshare-linux-x64.deb
```

**Other Linux:**

```sh
tar -xzf lanshare-linux-x64.tar.gz
./lanshare ~/Videos
```

**macOS:** the installer isn't signed or notarised by Apple, so macOS blocks it the first time. Try to open it once, then go to **System Settings → Privacy & Security** and choose **Open Anyway**. Afterwards, open **LAN Share** from Applications. To remove it, run `sudo rm -r "/Applications/LAN Share.app" /usr/local/bin/lanshare /usr/local/share/doc/lanshare`.

With the `.tar.gz` instead, remove macOS's download flag before the first run (on an Intel Mac, use the `macos-intel` file):

```sh
tar -xzf lanshare-macos-apple-silicon.tar.gz
xattr -d com.apple.quarantine lanshare
./lanshare ~/Movies
```

**FFmpeg (optional)**, for thumbnails and for playing every video format. Restart LAN Share after installing it.

| System | Command |
|---|---|
| Windows | `winget install ffmpeg` |
| macOS | `brew install ffmpeg` |
| Debian / Ubuntu | `sudo apt install ffmpeg` |

### First run

1. Open LAN Share and choose **Add folder**, or drop folders on the window.
2. Scan the QR code on **Home** with your phone, or type the address below it into any browser on your network, such as `http://192.168.0.10:8080`.

The folders are remembered. When you close the window, LAN Share keeps sharing and its icon stays next to the clock (in the menu bar on a Mac). To stop it, choose **Quit** in the icon's menu or **Settings → Quit LAN Share**. You can also have it quit when the window closes.

You can start it from a terminal too, with the folders to share:

```sh
.\lanshare-windows-x64.exe "D:\Movies" "D:\Photos"   # Windows
lanshare ~/Movies ~/Pictures                         # Linux, macOS
```

## How to use it

### The app window

| Screen | What it does |
| --- | --- |
| **Home** | Nearby devices, what they are doing right now, your shared folders, the QR code, and files you received |
| **Files** | Everything shared on the network: search, sort, view photos, play videos, send, delete |
| **Clipboard** | Notes and links that every connected device can see |
| **Settings** | Who can connect and what they may do, startup, appearance, TV and updates |

- **Send to a phone:** click the phone on Home and pick the files, or drop them on it. LAN Share must be open in the phone's browser, which asks before it accepts.
- **Videos:** **Play** uses this computer's own video player. **Play in browser** opens the web page, which converts other formats with FFmpeg, shows subtitles and remembers where you stopped.
- **Keys in Files:** arrows, `Enter` to open, `Backspace` to go up, `Delete`, and `Ctrl+F` (`Cmd+F` on a Mac) to search.

The rest of this section is about the web page that phones and other computers use.

### Find your way around on the web page

The home page shows the nearby devices, the videos you can continue watching, everything shared on the network, and other computers running LAN Share. The buttons at the top are:

| Button | What it does |
| --- | --- |
| **Settings** (gear) | Folders, permissions, PIN and startup. Shown only on the computer running LAN Share. |
| **Clipboard** | Text and links that every connected device can see |
| **Connect** | The QR code and address for adding another device |
| **Share** | Shares files or a folder from the device you are holding |

### Browse, search and download

1. Open a share, then open folders as usual. Your phone's Back button goes back one folder.
2. Sort by name, newest or largest, show only videos, photos, music or documents, and switch between list and grid. Each device remembers its own choice.
3. Type in **Search this share** to find files by name in every subfolder.
4. Use the download button beside a file, or **Download ZIP** for the whole folder.

Folders named like `The Matrix (1999)` show as a movie library, with posters if FFmpeg is installed. A picture with `poster`, `cover` or `folder` in its name is used first; otherwise the poster is a frame from the largest video.

Search and ZIP download don't work on FTP storage, and ZIP download doesn't work on folders shared from a browser.

### Watch videos, play music and view photos

- Tap a photo, song or video to open it. Move to the next one with the arrow buttons or the `←` `→` keys, or by swiping on a photo.
- **Subtitles:** put the `.srt` or `.vtt` file in the same folder. One that starts with the video's name is picked first.
- **Continue watching:** a video you leave after 30 seconds resumes where you stopped, on that device.
- **Other formats:** with FFmpeg, videos a browser can't play, such as MKV, AVI and HEVC, are converted while you watch. Without it, download them instead.

### Upload into a shared folder

1. On the computer, turn on **Settings → Let them upload into shared folders and the router drive**.
2. On any device, open the folder and choose **Upload**. On a computer you can also drag files into the page.

If the connection drops, keep the page open: the upload carries on where it stopped, for up to ten minutes. Picking the same file again within two days also continues it. This works for folders on the computer and for files sent to it, not for FTP storage.

An upload never overwrites a file: a second `photo.jpg` is saved as `photo (1).jpg`.

### Send files to one device

1. Open LAN Share on both devices. Each open page is listed under **Nearby devices**; **Rename** changes how yours appears.
2. Tap the other device and pick the files.
3. The other person chooses **Accept** or **Decline**. Accepted files go to that device's downloads.

Files sent to the computer running LAN Share are saved in `Downloads/LAN Share` without a prompt. You can turn this off in Settings.

### Share from a phone or another computer

Tap **Share**, name the device, and pick a folder or files. The files stay on the phone, and others fetch them from that tab, so don't close it while you share. To keep the page running when you switch apps or the screen goes off, a phone plays a sound you can't hear, and its notification says that LAN Share is running in the background. Leave that playing. The page also says whether background sharing is on. Some phones may still stop the page, for example in battery saver or when another app starts playing music. Opening the page again carries on. iPhones can share files but not folders. To stop, tap the **×** beside what you are sharing.

### Shared clipboard

Open **Clipboard**, type or paste text or a link, and press **Send** (`Ctrl+Enter`, or `Cmd+Enter` on a Mac). Every connected device sees it and can copy it. Notes are kept only in memory and are gone when the program stops.

### Approve new devices

Turn on **Settings → Approve new devices**, and a phone or computer that opens LAN Share for the first time waits until you choose **Allow** on the computer. Devices that are connected when you turn it on stay allowed. **Settings** lists the allowed devices, and a removed one has to ask again. It works with or without a PIN.

LAN Share recognises a browser by a cookie, so a device asks again after its browser data is cleared, or in a private window. TVs have no cookies and are recognised by their address.

### Watch on TV

1. Turn on **Settings → Watch on TV**.
2. On the TV, open its media player or source list and pick the entry that ends in **LAN Share**.

The TV sees the videos, music and photos in folders on this computer and in what phones and other computers are sharing right now, never other files, and can't change anything. It plays the files as they are, so the TV has to know the format. A TV can't type a PIN, so while this is on, **any device on your network can open those media files without the PIN**. Turn on **Approve new devices** as well to be asked about each TV. The TV plays the files itself, so it must know their format; an `.srt` file with the same name as the video is offered as subtitles.

### Delete files

Deleting is always possible on the computer itself, and off by default for other devices. Files in shared folders go to the Recycle Bin or Trash. On FTP storage **deleting is permanent**, and a folder must be empty first.

### Settings

Settings can only be changed on the computer running LAN Share, in the app window or on its web page.

| Setting | Default |
| --- | --- |
| Folders shared from this computer | None |
| Let other devices upload | Off |
| Accept files sent to this computer | On |
| Let other devices delete | Off |
| PIN lock (4 to 12 digits) | Off |
| Approve new devices | Off |
| Watch on TV | Off |
| Keep this computer awake while it's used | On |
| Start LAN Share with this computer | Off |
| When you close the window (app only) | Keep sharing |
| Appearance (app only) | Same as the system |
| Look for new versions (app only) | On |

If you later move the program, turn **Start LAN Share with this computer** off and on again.

### Updates

The app asks GitHub once a day whether there is a newer version, and **Update available** appears in the window. Nothing else is sent, and you can turn it off in Settings. LAN Share restarts only when no device is in the middle of a transfer.

### Add it to your home screen

**Add to Home screen** in your phone's browser gives you an app-like icon.

### Command line

```
lanshare [options] [folder ...]
```

| Option | Meaning |
|---|---|
| `folder ...` | Folders to share. They replace the remembered ones. |
| `--port <number>` | Port to listen on (default 8080) |
| `--upload` / `--no-upload` | Allow or stop uploads from other devices |
| `--pin <digits>` | Require a PIN on other devices; `--pin ""` removes it |
| `--ftp <url>` | Add an FTP folder, such as `ftp://192.168.0.1/usb`. Anonymous login only. |
| `--forget` | Forget the remembered folders and FTP servers |
| `--tray` | For starting at login: waits for the network first and doesn't show the window |
| `--no-window` | No app window, only the web page. Also used when there is no screen. |
| `--help`, `--version` | Show the options or the version |

The port, uploads, PIN, FTP servers and folders are remembered for the next run.

## Tech specs

| | |
| --- | --- |
| **Language** | Rust (2024 edition), async on Tokio |
| **Web server** | axum, built into the program |
| **App window** | egui and eframe, drawn with OpenGL. Not in the static Linux program. |
| **Web interface** | One HTML page with plain JavaScript and CSS, built into the program. No framework, and nothing loaded from other sites. |
| **Package** | A single executable. FFmpeg is optional and separate. |
| **Release builds** | Windows x64, Linux x64 (static with musl, and a `.deb` with the window), macOS Apple silicon and Intel |
| **Web port** | TCP 8080, on all IPv4 network interfaces. Change it with `--port`. |
| **Discovery port** | UDP 45454. Each computer announces itself every 5 seconds and drops off the list after 20 seconds of silence. |
| **TV port** | UDP 1900 (SSDP), only while **Watch on TV** is on |
| **Protocols** | HTTP with byte ranges for seeking, WebSocket for live devices and browser shares, anonymous FTP for router storage, UPnP/DLNA for TVs |
| **Encryption** | None (plain HTTP and FTP). See [Security](#security). |
| **Who can connect** | Private, link-local and loopback addresses only |

### How transfers work

- **Shared folders** are read straight from disk and streamed.
- **ZIP downloads** are made while they download, without compression and without a temporary file.
- **Browser shares and device-to-device sends** pass through the computer running LAN Share, which streams them from one browser to the other and doesn't store them.
- **Uploads** to this computer are written to a hidden part file (`.….lanshare-part`) beside the target, which gets its real name once it's complete. An abandoned one is removed after two days, at the next upload to that folder. Uploads to FTP storage that break off are removed at once.
- **Updates** come from this project's GitHub releases over HTTPS, and are used only if their SHA-256 checksum matches the one GitHub lists.

### Video conversion

Needs FFmpeg, including its `ffprobe` tool.

| | |
| --- | --- |
| **Played as is** | MP4, M4V, MOV and WebM with H.264, VP8, VP9 or AV1 video, and AAC, MP3, Opus, Vorbis or FLAC audio (or none) |
| **Converted** | Everything else, to MP4 with H.264 video up to 1920 pixels wide and AAC stereo audio. H.264 video is copied rather than re-encoded, which uses little processor time. |
| **Thumbnails** | JPEG, 360 pixels wide, made once and kept in the settings folder |

### Limits

| | |
| --- | --- |
| Search results | 300 files |
| Files in one send to a device | 1,000 |
| Shared clipboard | The last 50 notes, up to 20,000 characters each |
| Video conversions at once | 2; starting a third stops the oldest |
| Downloads at once from one FTP server | 3; starting a fourth stops the oldest |
| Wrong PINs | 5, then a one-minute wait for that device |

LAN Share sets no size limit of its own on files.

### Where data is kept

| | Windows | Linux, macOS |
| --- | --- | --- |
| Settings and thumbnails | `%APPDATA%\LAN Share` | `~/.config/lanshare` |
| Received files | `Downloads\LAN Share` | `~/Downloads/LAN Share` |

Delete the settings folder to start fresh.

## Security

LAN Share is meant for a network you trust, such as your home Wi-Fi.

- Without a PIN, **anyone on the network** can see and download everything you share. Set a PIN or turn on **Approve new devices** if guests use your Wi-Fi.
- Traffic is plain HTTP, **not encrypted**, and that includes the PIN. Don't use it on public Wi-Fi.
- Connections from public internet addresses are refused. Don't forward its port on your router or put it behind a reverse proxy or tunnel: visitors would then appear to come from your own network.
- Five wrong PINs lock a device out for a minute.
- **Watch on TV** opens your media files, and those that other devices share, to the network without the PIN. Documents and other files stay behind it.
- The PIN is stored unencrypted in the settings file.
- Entering the PIN once keeps a browser signed in for up to a year, or until you change the PIN. The computer running LAN Share never needs it.
- Settings can only be changed on that computer.

## Troubleshooting

**Another device can't open the address.** Check that both are on the same network, not guest Wi-Fi, which usually isolates devices. Allow LAN Share through the computer's firewall. A VPN on either device can also get in the way.

**"Can't use port 8080".** Another program uses the port. Choose **Use a free port** in the window, or start with `--port 9000`.

**Videos don't play, or there are no thumbnails.** Install FFmpeg and restart LAN Share. Settings shows whether it was found.

**The TV doesn't find this computer.** UDP port 1900 must be allowed by the firewall, and the TV must be on the same network. Some TVs look for new media sources only when they start.

**Other LAN Share computers don't appear.** UDP port 45454 must be allowed by the firewall. Discovery assumes a typical home network (a `/24` subnet). Opening the other computer's address directly still works.

**The router's USB drive doesn't appear.** LAN Share looks for anonymous FTP at the `.1` address of your network. For anything else, use `--ftp`.

## Build from source

Install [Rust](https://rustup.rs) (a recent stable version), then:

```sh
git clone https://github.com/BharathMuppaneni571/LANShare.git
cd LANShare
cargo build --release
```

The program is `target/release/lanshare` (`lanshare.exe` on Windows). Run the tests with `cargo test`.

| File | Contents |
|---|---|
| `src/main.rs` | Web server, file access, uploads, FTP, device-to-device transfers |
| `src/window/` | The app window: one file per screen, plus its design (`theme.rs`, `icons.rs`), work off the screen (`backend.rs`) and the tray icon |
| `src/index.html` | The whole web interface |
| `src/config.rs` | Saved settings, folder picker, start with the computer |
| `src/media.rs` | FFmpeg thumbnails and video conversion |
| `src/discover.rs` | Finding other LAN Share computers |
| `src/access.rs` | Approving new devices |
| `src/activity.rs` | What devices are doing right now |
| `src/awake.rs` | Keeping the computer awake while it's used |
| `src/resume.rs` | Uploads that carry on after a break |
| `src/dlna.rs` | Watch on TV |
| `src/update.rs` | New versions |

### Publishing a release

[GitHub Actions](.github/workflows/release.yml) tests and builds every push to `main` on Windows, Linux and macOS. To publish a release:

1. Set the new `version` in `Cargo.toml`, run `cargo build` to update `Cargo.lock`, then commit and push both.
2. Push a tag with the same version:

   ```sh
   git tag v0.1.1
   git push origin v0.1.1
   ```

   Or, on GitHub's website: **Releases → Draft a new release**, type the new tag under **Choose a tag**, and publish. The downloads appear on that release once they're built.

The workflow builds the downloads for every system (see [package.sh](package.sh)) and publishes them on the Releases page.

## License

[MIT](LICENSE) © BreysonLabs · [breysonlabs.in](https://breysonlabs.in)

## Third-party software and licences

LAN Share is built on great open-source work. These libraries are used directly, each under its own licence:

| Library | Used for | Licence |
| --- | --- | --- |
| [axum](https://github.com/tokio-rs/axum) | Web server and WebSockets | MIT |
| [tokio](https://github.com/tokio-rs/tokio) and tokio-stream | Async runtime and streaming | MIT |
| [tower](https://github.com/tower-rs/tower) and [tower-http](https://github.com/tower-rs/tower-http) | Serving files | MIT |
| [futures-util](https://github.com/rust-lang/futures-rs) | Reading uploads as a stream | MIT or Apache-2.0 |
| [serde](https://github.com/serde-rs/serde) and [serde_json](https://github.com/serde-rs/json) | Settings and messages (JSON) | MIT or Apache-2.0 |
| [suppaftp](https://github.com/veeso/suppaftp) | FTP storage | MIT or Apache-2.0 |
| [zip](https://github.com/zip-rs/zip2) | ZIP downloads | MIT |
| [trash](https://github.com/Byron/trash-rs) | Recycle Bin and Trash | MIT |
| [qrcode](https://github.com/kennytm/qrcode-rust) | QR codes | MIT or Apache-2.0 |
| [mime_guess](https://github.com/abonander/mime_guess) | Recognising file types | MIT |
| [egui and eframe](https://github.com/emilk/egui) | App window | MIT or Apache-2.0 |
| [image](https://github.com/image-rs/image) | Pictures in the app window | MIT or Apache-2.0 |
| [rfd](https://github.com/PolyMeilex/rfd) | File and folder dialogs | MIT |
| [tray-icon](https://github.com/tauri-apps/tray-icon) | Tray and menu bar icon | MIT or Apache-2.0 |
| [ureq](https://github.com/algesten/ureq) | Downloading updates | MIT or Apache-2.0 |
| [sha2](https://github.com/RustCrypto/hashes) | Checking updates | MIT or Apache-2.0 |
| [socket2](https://github.com/rust-lang/socket2) | Being found by TVs | MIT or Apache-2.0 |
| [windows-sys](https://github.com/microsoft/windows-rs) | Windows system calls (Windows only) | MIT or Apache-2.0 |
| [objc2](https://github.com/madsmtm/objc2) | macOS system calls (macOS only) | MIT |

These libraries bring in others of their own. Most are also MIT or Apache-2.0; a few use similar licences, such as matchit (MIT and BSD-3-Clause), zlib-rs (Zlib), libloading (ISC), and ring and rustls-webpki, which secure the update download (ISC). The direct list is in [Cargo.toml](Cargo.toml), and every library with its exact version is in [Cargo.lock](Cargo.lock).

Downloads after version 0.1.0 come with the full licence texts: `THIRD-PARTY-LICENSES.txt` inside the Linux and macOS files, and `lanshare-windows-x64-licenses.txt` beside the Windows program.

**[FFmpeg](https://ffmpeg.org)** is optional and isn't included. If you install it, LAN Share runs it as a separate program. It has [its own licence](https://ffmpeg.org/legal.html): LGPL 2.1 or later, or GPL 2 or later when built with certain optional parts.

The app window uses the [Inter](https://github.com/rsms/inter) typeface on macOS and Linux ([SIL Open Font License 1.1](assets/fonts/Inter-LICENSE.txt)). On Windows it uses the system's own Segoe UI.

The web page loads no third-party scripts, fonts or icon sets. Its gear icon closely follows the one in [Feather](https://github.com/feathericons/feather) (MIT).
