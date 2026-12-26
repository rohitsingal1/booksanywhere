#!/bin/sh
# Removes what Wine's and TigerVNC's packages bring along but Tally in a browser never uses:
# 3D drivers, video codecs, scanners, cameras, PostScript, Perl. Run by build-root.sh.
# The packages that stay no longer have all their "dependencies", so don't use apt after this.
set -eu
drop='
  libllvm20 mesa-libgallium libgl1-mesa-dri libglx-mesa0
  libavcodec60 libavutil58 libswresample4 libasound2-plugins libcodec2-1.2 libx264-164 libx265-199
  libaom3 libsvtav1enc1d1 librav1e0 libdav1d7 libvpx9 libvpl2 libxvidcore4 libzvbi0t64 libzvbi-common
  libheif1 libheif-plugin-aomdec libjxl0.7 libhwy1t64 libjack-jackd2-0
  libsane1 libsane-common libsnmp40t64 libsnmp-base libpoppler134 libpoppler-glib8t64 poppler-data
  libgphoto2-6t64 libgphoto2-port12t64 libgd3
  libgs10 libgs10-common libgs-common libspectre1 libijs-0.35 libjbig2dec0 fonts-urw-base35
  perl perl-modules-5.38 libperl5.38t64 libfile-readbackwards-perl
  iso-codes udev pci.ids'
found=$(for name in $drop; do dpkg-query -W -f='${db:Status-Abbrev}${Package}:${Architecture}\n' "$name*" 2>/dev/null |
  sed -n "s/^ii *\($name:.*\)$/\1/p"; done)
# shellcheck disable=SC2086
dpkg --purge --force-depends $found libicu74:i386 libxml2:i386

# Fonts: keep Latin, symbols and the scripts used in India.
find /usr/share/fonts/truetype/noto -name '*.ttf' \
  ! -name 'NotoSans-*' ! -name 'NotoSansMono*' ! -name 'NotoSansSymbols*' ! -name 'NotoSansMath*' \
  ! -name 'NotoSansDevanagari*' ! -name 'NotoSansBengali*' ! -name 'NotoSansGujarati*' \
  ! -name 'NotoSansGurmukhi*' ! -name 'NotoSansKannada*' ! -name 'NotoSansMalayalam*' \
  ! -name 'NotoSansOriya*' ! -name 'NotoSansTamil*' ! -name 'NotoSansTelugu*' \
  ! -name 'NotoSansArabic*' ! -name 'NotoNastaliqUrdu*' -delete
fc-cache -f 2>/dev/null || true

# Nothing that we run may miss a library now.
missing=$(for file in /usr/bin/Xvnc /usr/bin/openbox /usr/bin/xauth /usr/bin/python3 /opt/wine-stable/bin/wineserver \
  /opt/wine-stable/lib/wine/*-unix/ntdll.so /opt/wine-stable/lib/wine/*-unix/win32u.so \
  /opt/wine-stable/lib/wine/*-unix/winex11.so /usr/lib/*/libfreetype.so.6 /usr/lib/*/libfontconfig.so.1 \
  /usr/lib/*/libgnutls.so.30 /usr/lib/*/libcups.so.2 /usr/lib/*/libdbus-1.so.3; do
  [ -e "$file" ] || continue
  ldd "$file" 2>/dev/null | grep 'not found' | grep -v 'ntdll.so\|win32u.so' | sed "s#^#$file#"
done)
[ -z "$missing" ] || { echo "The trimmed system misses libraries:$missing" >&2; exit 1; }
