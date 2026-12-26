#!/bin/sh
# Runs inside a bare Ubuntu 24.04 and turns it into the small system the Windows app installs in WSL.
# Tally is NOT included.
set -eu
export DEBIAN_FRONTEND=noninteractive
cat > /etc/dpkg/dpkg.cfg.d/slim <<'IN'
path-exclude=/usr/share/doc/*
path-include=/usr/share/doc/*/copyright
path-exclude=/usr/share/man/*
path-exclude=/usr/share/info/*
path-exclude=/usr/share/locale/*
IN
dpkg --add-architecture i386
apt-get update
apt-get install -y --no-install-recommends ca-certificates curl
# TallyPrime 7.2.1 crashes at start in Ubuntu's Wine 9.0 and runs in WineHQ's 11.0.
# Pinned: try a newer Wine with the real Tally before changing it.
wine_version=11.0.0.0~noble-1
curl -fsSL https://dl.winehq.org/wine-builds/winehq.key -o /etc/apt/keyrings/winehq.asc
echo "deb [arch=amd64,i386 signed-by=/etc/apt/keyrings/winehq.asc] https://dl.winehq.org/wine-builds/ubuntu noble main" \
  > /etc/apt/sources.list.d/winehq.list
apt-get update
apt-get install -y --no-install-recommends \
  winehq-stable=$wine_version wine-stable=$wine_version \
  wine-stable-amd64=$wine_version wine-stable-i386:i386=$wine_version \
  tigervnc-standalone-server xauth openbox python3-aiohttp \
  tzdata fonts-liberation fonts-noto-core
# Only noVNC's web files. Its package would also bring Node.js and a proxy we don't use.
cd /tmp
apt-get download novnc
dpkg-deb -x novnc_*.deb novnc
mkdir -p /usr/share/novnc
cp -r novnc/usr/share/novnc/core novnc/usr/share/novnc/vendor /usr/share/novnc/
mkdir -p /usr/share/doc/novnc && cp novnc/usr/share/doc/novnc/copyright /usr/share/doc/novnc/
rm -rf novnc novnc_*.deb
cd /

# Wine's DLLs carry hundreds of MB of debugging data. Remove that, then the tool that did it.
apt-get install -y --no-install-recommends binutils-mingw-w64-x86-64 binutils-mingw-w64-i686
strip_all() {
  find "$1" -type f \( -name '*.dll' -o -name '*.exe' -o -name '*.drv' -o -name '*.sys' -o -name '*.ocx' \
    -o -name '*.cpl' -o -name '*.acm' -o -name '*.ax' -o -name '*.tlb' -o -name '*.com' \) -print0 |
    xargs -0 -n 20 -P 4 "$2" --strip-debug
}
strip_all /opt/wine-stable/lib/wine/x86_64-windows x86_64-w64-mingw32-strip
strip_all /opt/wine-stable/lib/wine/i386-windows i686-w64-mingw32-strip
# Wine only trusts its own files if this mark is still there.
for f in /opt/wine-stable/lib/wine/x86_64-windows/ntdll.dll /opt/wine-stable/lib/wine/i386-windows/ntdll.dll; do
  grep -q 'Wine builtin DLL' "$f" || { echo "$f lost its Wine mark" >&2; exit 1; }
done
apt-get purge -y binutils-mingw-w64-x86-64 binutils-mingw-w64-i686 curl
# Only needed to compile programs against Wine.
find /opt/wine-stable -name '*.a' -delete
rm -rf /opt/wine-stable/include
apt-get autoremove -y --purge
sh /tmp/trim.sh   # last use of apt and dpkg

userdel -r ubuntu 2>/dev/null || true
useradd --uid 1000 --create-home --shell /bin/sh tally
mkdir -p /app /data /exports /installer
apt-get clean
rm -rf /var/lib/apt/lists/* /var/cache/apt/*.bin /var/log/*.log /var/log/apt
# Every installation makes its own identity on first start.
: > /etc/machine-id
# The Windows app compares this with SYSTEM in main.rs. Raise both when an old system no longer works.
echo 2 > /etc/anywhere-system
cat > /etc/wsl.conf <<'IN'
# Keep people who use Tally here away from the rest of the Windows PC:
# only the three chosen folders are mounted, and Windows programs can't be started.
[automount]
enabled=false
[interop]
enabled=false
appendWindowsPath=false
[network]
hostname=tally
IN
cat > /usr/local/bin/anywhere <<'IN'
#!/bin/sh
export PYTHONPATH=/app PYTHONDONTWRITEBYTECODE=1
exec python3 -m anywhere.appliance "$@"
IN
chmod 755 /usr/local/bin/anywhere
