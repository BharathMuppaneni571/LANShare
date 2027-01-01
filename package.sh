#!/usr/bin/env bash
# Puts the downloads for this system in dist/. Used by .github/workflows/release.yml.
# Usage: package.sh <folder with the built program> <download name>
set -euo pipefail
bin=$1 name=$2
version=$(tr -d '\r' < Cargo.toml | sed -n 's/^version = "\(.*\)"$/\1/p')
mkdir -p dist

if [ -f "$bin/lanshare.exe" ]; then
  cp "$bin/lanshare.exe" "dist/$name.exe"
  exit
fi

tar -czf "dist/$name.tar.gz" -C "$bin" lanshare
root=$(mktemp -d)
chmod 755 "$root"

if [ "$(uname)" = Darwin ]; then
  mkdir -p "$root/usr/local/bin"
  install -m 755 "$bin/lanshare" "$root/usr/local/bin/lanshare"
  pkgbuild --root "$root" --identifier io.github.bharathmuppaneni571.lanshare --version "$version" --install-location / "dist/$name.pkg"
else
  install -Dm755 "$bin/lanshare" "$root/usr/bin/lanshare"
  install -Dm644 src/icon-512.png "$root/usr/share/icons/hicolor/512x512/apps/lanshare.png"
  mkdir -p "$root/usr/share/applications" "$root/DEBIAN"
  cat > "$root/usr/share/applications/lanshare.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=LAN Share
Comment=Share folders with every device on your network
Exec=lanshare
Icon=lanshare
Terminal=true
Categories=Network;FileTransfer;
EOF
  cat > "$root/DEBIAN/control" <<EOF
Package: lanshare
Version: $version
Architecture: amd64
Maintainer: Bharath Muppaneni <42097066+BharathMuppaneni571@users.noreply.github.com>
Recommends: ffmpeg
Suggests: zenity
Section: net
Priority: optional
Homepage: https://github.com/BharathMuppaneni571/LANShare
Description: Share folders with every device on your local network
 Phones and computers only need a web browser.
EOF
  dpkg-deb -Zxz --root-owner-group --build "$root" "dist/$name.deb" # xz: older Debian can't read the zstd default
fi
