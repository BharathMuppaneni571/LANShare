# LAN Share

Share folders with every phone, tablet and computer on your home network. Run one small program on one computer; everything else just needs a web browser. No accounts, no cloud, nothing to install on your phone.

Written in Rust, as a single executable with the web page built in. Runs on Windows, Linux and macOS.

- [Features](#features)
- [Install](#install)
- [Quick start](#quick-start)
- [Using it](#using-it)
- [Command line](#command-line)
- [Settings and files](#settings-and-files)
- [Security](#security)
- [Troubleshooting](#troubleshooting)
- [Build from source](#build-from-source)
- [Publishing a release](#publishing-a-release)

## Features

**Browse and download**
- Share any number of folders; sort, filter, and switch between list and grid views
- Search by file name, and download a whole folder as a ZIP
- View photos, and play music and videos, right in the browser

**Video**
- Seeking, subtitles (`.srt` and `.vtt` files in the same folder), and "Continue watching" on each device
- With [FFmpeg](https://ffmpeg.org) installed: thumbnails, posters, and on-the-fly conversion of formats browsers can't play, such as MKV, AVI and HEVC

**Send and receive**
- Upload from any device into the shared folders (off by default; never overwrites a file)
- Share a folder or files *from* a phone or another computer, straight from its browser
- Send files to one nearby device, which accepts or declines
- A shared clipboard for text and links

**Network**
- QR code for connecting phones
- Detects a USB drive shared by your router over FTP, and can add other FTP servers
- Finds other computers running LAN Share on the same network
- Optional PIN lock

### Differences between systems

| | Windows | Linux | macOS |
|---|:-:|:-:|:-:|
| Everything listed above | ✅ | ✅ | ✅ |
| "Add folder…" opens a folder picker | ✅ | needs `zenity` | ✅ |
| Tray icon | ✅ | – | – |

Without `zenity`, type the folder's path in Settings instead.

## Install

Download the file for your system from the [Releases page](https://github.com/BharathMuppaneni571/LANShare/releases). If there is no release yet, [build from source](#build-from-source).

| System | File |
|---|---|
| Windows 10/11, 64-bit | `lanshare-windows-x64.exe` |
| Debian, Ubuntu, Mint (64-bit Intel/AMD) | `lanshare-linux-x64.deb` |
| Any other Linux (64-bit Intel/AMD) | `lanshare-linux-x64.tar.gz` |
| Mac with Apple silicon (M1 or later) | `lanshare-macos-apple-silicon.pkg` |
| Mac with an Intel processor | `lanshare-macos-intel.pkg` |

`SHA256SUMS.txt` in each release lists the checksums. The Mac versions also come as `.tar.gz`, without an installer.

**Windows:** there is nothing to install: put the `.exe` where you want to keep it and run it. It isn't code-signed, so SmartScreen may warn you: choose **More info → Run anyway**. When the firewall asks, allow access on **private networks**, or other devices won't be able to connect.

**Debian, Ubuntu, Mint:** install the package, then start **LAN Share** from the applications menu or run `lanshare` in a terminal. To remove it, run `sudo apt remove lanshare`.

```sh
sudo apt install ./lanshare-linux-x64.deb
```

**Other Linux:**

```sh
tar -xzf lanshare-linux-x64.tar.gz
./lanshare ~/Videos
```

**macOS:** the installer isn't signed or notarised by Apple, so macOS blocks it the first time. Try to open it once, then go to **System Settings → Privacy & Security** and choose **Open Anyway**. Afterwards, run `lanshare` in Terminal. To remove it, run `sudo rm /usr/local/bin/lanshare`.

**FFmpeg (optional)**, for thumbnails and for playing every video format. Restart LAN Share after installing it.

| System | Command |
|---|---|
| Windows | `winget install ffmpeg` |
| macOS | `brew install ffmpeg` |
| Debian / Ubuntu | `sudo apt install ffmpeg` |

## Quick start

1. Start LAN Share with the folders you want to share:

   ```sh
   .\lanshare-windows-x64.exe "D:\Movies" "D:\Photos"   # Windows
   lanshare ~/Movies ~/Pictures                         # Linux, macOS
   ```

2. Scan the QR code in the terminal with your phone, or open the address printed below it, such as `http://192.168.0.10:8080`.

The folders are remembered, so next time you can start it without any. You can also start it with no folders and add them in the browser: open `http://localhost:8080` on the same computer, then **Settings → Add folder…**.

To stop it, press `Ctrl+C`, or choose **Settings → Quit LAN Share** on the computer (on Windows also **Quit** in the tray icon's menu).

## Using it

- **Settings** can only be changed on the computer running LAN Share. There you add and remove folders, allow uploads and deleting, set the PIN, choose whether the computer accepts files sent to it, and have LAN Share start with the computer. If you later move the program, turn that last one off and on again.
- **Share** (on any device) shares files or a folder from that device's browser. Keep the page open with the screen on while others download. iPhones can share files but not folders.
- **Sending to a device:** every open LAN Share page is listed as a nearby device. Files sent to the computer itself are saved in `Downloads/LAN Share` without a prompt; you can turn this off in Settings.
- **Deleting** is always possible on the computer itself, and off by default for other devices. Files in shared folders go to the Recycle Bin or Trash. On FTP storage **deleting is permanent**.
- **Add to Home screen** in your phone's browser gives you an app-like icon.

Search and ZIP download don't work on FTP storage, and ZIP download doesn't work on folders shared from a browser.

## Command line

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
| `--tray` | For starting at login: waits for the network first. On Windows it also hides the terminal window, leaving the tray icon. |
| `--help`, `--version` | Show the options or the version |

The port, uploads, PIN, FTP servers and folders are remembered for the next run.

## Settings and files

| | Windows | Linux, macOS |
|---|---|---|
| Settings and thumbnails | `%APPDATA%\LAN Share` | `~/.config/lanshare` |
| Received files | `Downloads\LAN Share` | `~/Downloads/LAN Share` |

Delete the settings folder to start fresh. The shared clipboard is kept only in memory and is gone when the program stops.

LAN Share uses TCP port 8080 for the web page (change it with `--port`) and UDP port 45454 to find other LAN Share computers.

## Security

LAN Share is meant for a network you trust, such as your home Wi-Fi.

- Without a PIN, **anyone on the network** can see and download everything you share. Set a PIN if guests use your Wi-Fi.
- Traffic is plain HTTP, **not encrypted**, and that includes the PIN. Don't use it on public Wi-Fi.
- Connections from public internet addresses are refused. Don't forward its port on your router or put it behind a reverse proxy or tunnel: visitors would then appear to come from your own network.
- Five wrong PINs lock a device out for a minute.
- The PIN is stored unencrypted in the settings file.

## Troubleshooting

**Another device can't open the address.** Check that both are on the same network, not guest Wi-Fi, which usually isolates devices. Allow LAN Share through the computer's firewall. A VPN on either device can also get in the way.

**"Can't use port 8080".** LAN Share is probably already running (look in the tray on Windows), or another program uses the port. Try `--port 9000`.

**Videos don't play, or there are no thumbnails.** Install FFmpeg and restart LAN Share. Settings shows whether it was found.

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
| `src/index.html` | The whole web interface |
| `src/config.rs` | Saved settings, folder picker, start with the computer |
| `src/media.rs` | FFmpeg thumbnails and video conversion |
| `src/discover.rs` | Finding other LAN Share computers |
| `src/tray.rs` | Windows tray icon |

## Publishing a release

GitHub Actions tests and builds every push to `main` on Windows, Linux and macOS. To publish a release:

1. Set the new `version` in `Cargo.toml`, run `cargo build` to update `Cargo.lock`, then commit and push both.
2. Push a tag with the same version:

   ```sh
   git tag v0.1.1
   git push origin v0.1.1
   ```

The workflow builds the downloads for every system (see `package.sh`) and publishes them on the Releases page.
