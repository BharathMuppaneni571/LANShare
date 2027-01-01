#!/usr/bin/env bash
# Puts the downloads for this system in dist/. Used by .github/workflows/release.yml.
# Usage: package.sh <folder with the built program> <download name>
set -euo pipefail
bin=$1 name=$2
version=$(tr -d '\r' < Cargo.toml | sed -n 's/^version = "\(.*\)"$/\1/p')
mkdir -p dist
target=$(basename "$(dirname "$bin")") # target/<rust target>/release
python=$(command -v python || command -v python3)
notices=$(mktemp)
"$python" licenses.py "$target" > "$notices"

if [ -f "$bin/lanshare.exe" ]; then
  cp "$bin/lanshare.exe" "dist/$name.exe"
  { cat LICENSE; echo; cat "$notices"; } > "dist/$name-licenses.txt" # the .exe stands alone, so its notices sit beside it
  exit
fi

# On Linux there are two programs: the static one without a window, and the one with a window, which comes as a .deb.
if [[ $target != *-linux-gnu ]]; then
  files=$(mktemp -d)
  install -m 755 "$bin/lanshare" "$files/lanshare"
  install -m 644 LICENSE "$files/LICENSE"
  install -m 644 "$notices" "$files/THIRD-PARTY-LICENSES.txt"
  tar -czf "dist/$name.tar.gz" -C "$files" lanshare LICENSE THIRD-PARTY-LICENSES.txt
fi
[[ $target == *-musl ]] && exit
root=$(mktemp -d)
chmod 755 "$root"

if [ "$(uname)" = Darwin ]; then
  app="$root/Applications/LAN Share.app/Contents"
  mkdir -p "$app/MacOS" "$app/Resources" "$root/usr/local/bin" "$root/usr/local/share/doc/lanshare"
  install -m 755 "$bin/lanshare" "$app/MacOS/lanshare"
  sed "s/__VERSION__/$version/g" packaging/Info.plist > "$app/Info.plist"
  icons="$(mktemp -d)/LANShare.iconset"
  mkdir "$icons"
  for size in 16 32 128 256; do
    sips -z $size $size src/icon-512.png --out "$icons/icon_${size}x${size}.png" > /dev/null
    sips -z $((size * 2)) $((size * 2)) src/icon-512.png --out "$icons/icon_${size}x${size}@2x.png" > /dev/null
  done
  iconutil -c icns "$icons" -o "$app/Resources/LANShare.icns"
  codesign --force --sign - "$root/Applications/LAN Share.app"
  ln -s "/Applications/LAN Share.app/Contents/MacOS/lanshare" "$root/usr/local/bin/lanshare" # for use in Terminal
  install -m 644 "$files/LICENSE" "$files/THIRD-PARTY-LICENSES.txt" "$root/usr/local/share/doc/lanshare/"
  parts=$(mktemp)
  pkgbuild --analyze --root "$root" "$parts"
  plutil -replace 0.BundleIsRelocatable -bool NO "$parts" # always /Applications, even if another copy lies somewhere
  pkgbuild --root "$root" --component-plist "$parts" --identifier io.github.bharathmuppaneni571.lanshare --version "$version" --install-location / "dist/$name.pkg"
else
  install -Dm755 "$bin/lanshare" "$root/usr/bin/lanshare"
  install -Dm644 LICENSE "$root/usr/share/doc/lanshare/copyright"
  install -Dm644 "$notices" "$root/usr/share/doc/lanshare/THIRD-PARTY-LICENSES.txt"
  install -Dm644 src/icon-512.png "$root/usr/share/icons/hicolor/512x512/apps/lanshare.png"
  mkdir -p "$root/usr/share/applications" "$root/DEBIAN"
  cat > "$root/usr/share/applications/lanshare.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=LAN Share
Comment=Share folders with every device on your network
Exec=lanshare
Icon=lanshare
StartupWMClass=lanshare
Terminal=false
Categories=Network;FileTransfer;
EOF
  cat > "$root/DEBIAN/control" <<EOF
Package: lanshare
Version: $version
Architecture: amd64
Maintainer: Bharath Muppaneni <42097066+BharathMuppaneni571@users.noreply.github.com>
Depends: libc6 (>= 2.35), libgcc-s1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxrandr2, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-egl1, libegl1, libgl1
Recommends: ffmpeg, xdg-utils, xdg-desktop-portal
Suggests: zenity
Section: net
Priority: optional
Homepage: https://github.com/BharathMuppaneni571/LANShare
Description: Share folders with every device on your local network
 Opens in a window of its own. Phones and other computers only need a web browser.
EOF
  dpkg-deb -Zxz --root-owner-group --build "$root" "dist/${name%-deb}.deb" # xz: older Debian can't read the zstd default
fi
