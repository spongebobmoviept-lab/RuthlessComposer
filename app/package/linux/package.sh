#!/usr/bin/env bash
# Linux: a portable folder as .tar.gz (also what an update downloads), a .deb, and the checksums.
#   package.sh [output folder]     default: <build folder>/dist
# Nothing is uploaded and nothing is installed. Build it on the oldest Linux it has to run on: it needs
# at least the C library of the computer it was built on.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); package=$(dirname "$here"); native=$(cd "$package/../.." && pwd)
dist=$(realpath -m "${1:-${CARGO_TARGET_DIR:-$native/target-field}/dist}")
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
version=$("$package/build.sh" "$work/stage")
name=composer-$version
mv "$work/stage" "$work/$name"
arch=$(uname -m)

# Libraries, each in its own folder, so that only a missing one is ever used.
where() { ldconfig -p 2>/dev/null | awk -v n="$1" '$1==n && /x86-64|AArch64/ {if(!f)print $NF; f=1}'; }
grep -v '^#' "$here/libraries" | while read -r l; do
  p=$(where "$l"); [ -n "$p" ] || { echo "not on this computer, left out: $l" >&2; continue; }
  mkdir -p "$work/$name/app/lib/$l"; cp -L "$p" "$work/$name/app/lib/$l/$l"
done
# What the programs are linked to, besides the C library, has to be there too.
for b in "$work/$name/app/composer-app"; do
  [ -f "$b" ] || continue
  ldd "$b" | awk '/=> \//{print $1" "$3}' | while read -r l p; do
    case $l in libc.so.*|libm.so.*|libdl.so.*|libpthread.so.*|librt.so.*|ld-linux*) continue;; esac
    mkdir -p "$work/$name/app/lib/$l"; cp -L "$p" "$work/$name/app/lib/$l/$l"
  done
done
glibc=$(for b in "$work/$name/app/composer-app" "$work/$name/composer"  "$work/$name"/app/lib/*/*; do [ -f "$b" ] && objdump -T "$b" 2>/dev/null; done | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -1)
chmod -R u=rwX,go=rX "$work/$name"

mkdir -p "$dist"
tarball=$name-linux-$arch.tar.gz
tar -C "$work" --owner=0 --group=0 --numeric-owner --sort=name -czf "$dist/$tarball" "$name"

deb=$work/deb; mkdir -p "$deb/DEBIAN" "$deb/opt" "$deb/usr/bin" "$deb/usr/share/applications" "$deb/usr/share/icons/hicolor/scalable/apps" "$deb/usr/share/doc/c4composer"
cp -r "$work/$name" "$deb/opt/c4composer"
ln -s /opt/c4composer/composer "$deb/usr/bin/c4composer"
cp "$here/c4composer.desktop" "$deb/usr/share/applications/"
cp "$here/composer.svg" "$deb/usr/share/icons/hicolor/scalable/apps/c4composer.svg"
printf 'Composer. MIT license. Libraries in /opt/c4composer/app/lib are unchanged copies from the\nLinux it was built on, under their own free licenses (MIT, HPND, BSD, Apache 2.0, GPL 3 with the GCC runtime exception).\n' > "$deb/usr/share/doc/c4composer/copyright"
size=$(du -sk --exclude=DEBIAN "$deb" | cut -f1)
# Only the C library is needed, so it also installs without internet. The rest comes along.
cat > "$deb/DEBIAN/control" <<T
Package: c4composer
Version: $version
Architecture: $(dpkg --print-architecture)
Maintainer: Composer <composer@example.invalid>
Installed-Size: $size
Depends: libc6 (>= $glibc)
Recommends: libgl1, libegl1, libx11-6, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, gnome-keyring | kwalletmanager
Section: utils
Priority: optional
Description: Independent, native program to set up and program Control4 systems
 One window, no browser. Everything it needs is included.
T
chmod -R u=rwX,go=rX "$deb"
dpkg-deb --root-owner-group -b "$deb" "$dist/c4composer_${version}_$(dpkg --print-architecture).deb" >&2
(cd "$dist" && sha256sum "$tarball" "c4composer_${version}_$(dpkg --print-architecture).deb" > SHA256SUMS)
echo "needs glibc $glibc or newer" >&2
ls -l "$dist" >&2
