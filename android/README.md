# LAN Share for Android

Shares a folder or files from a phone with everyone on the same Wi-Fi, also with the screen off. The files stay on the phone.

- With a computer that runs LAN Share, the phone's files show up there, next to everything else.
- When that computer goes away, the phone takes over by itself, with the same PIN and settings, until it's back.
- Without a computer, pick **This phone**.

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
| `core` | Finding computers, connecting, and sending files. Plain Kotlin, runs without Android. |
| `app` | The screens, picking folders, the notification, and the server on the phone. |
| `smoke.py` | Tries the app on an emulator against the real LAN Share. GitHub runs it after every change. |
