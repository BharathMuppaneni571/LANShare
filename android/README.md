# LAN Share for Android

See, play and share files with everyone on the same Wi-Fi. What you share stays on the phone, and goes on with the screen off.

- **Home:** the devices that are here, and everything that computers and phones share. Play videos and music, look at photos, or download files and whole folders.
- **Share:** a folder or files from this phone.
- **Send and receive:** files for one device, which is asked first. They arrive in Downloads, in the LAN Share folder.
- **Notes:** links and text, on every device.
- **The phone as the host:** with a PIN and approval, like on a computer. When the computer goes away, a phone that shares takes over by itself until it's back. The host can also be handed over to another device.
- **Pairing:** scan the QR code of LAN Share with the phone's camera, and tap **Open in the app** on the page.

## Building

Open this folder in Android Studio, or run `./gradlew :app:assembleDebug`. It needs the rest of the repository next to it.

Sharing without a computer needs LAN Share itself, which is written in Rust. Install [Rust](https://rustup.rs) once, and its Android targets:

```
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
```

It also needs Android's NDK, version 29.0.14206865: in Android Studio, **Tools > SDK Manager > SDK Tools > Show Package Details > NDK (Side by side)**.

Without these, a debug build still works, but can only share through a computer. A release build stops with an error.

## Parts

| Where | What |
| --- | --- |
| `core` | Finding computers, connecting, reading and sending files. Plain Kotlin, runs without Android. |
| `app` | The screens, the player, downloads, the notification, and the server on the phone. |
| `smoke.py` | Tries the app on an emulator against the real LAN Share. GitHub runs it after every change. |
