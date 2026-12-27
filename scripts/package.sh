#!/usr/bin/env bash
# Build the one-click Windows installer and the Linux packages (.deb and AppImage). Everything happens inside Docker; it asks for your sudo password.
#   scripts/package.sh
# Uses the ecombites-oms build image (Rust, Tauri, cargo-xwin, NSIS), so nothing is installed here.
set -euo pipefail
cd "$(dirname "$0")/.."
image="${BUILD_IMAGE:-ecombites-oms-dev:latest}"
# Cloudflare's tunnel program, pinned by version and SHA-256 (as in ecombites-oms).
cloudflared_version="2026.12.0"
cloudflared_sha256="55a73f40dfac9bee4a3bde83d8e8ff9364ba35816c4921adca949dc4fb9ba3ef"

mkdir -p dist/stage dist/bundle
exec > >(tee dist/build.log) 2>&1

sudo docker image inspect "$image" >/dev/null 2>&1 || {
  echo "Build image $image not found. Create it with: cd ../ecombites-oms && sudo docker compose build dev"
  exit 1
}

echo "==> 1/3 The Linux system"
if ! echo "$cloudflared_sha256  dist/stage/cloudflared" | sha256sum -c --quiet - >/dev/null 2>&1; then
  curl -fSL --retry 3 -o dist/stage/cloudflared \
    "https://github.com/cloudflare/cloudflared/releases/download/$cloudflared_version/cloudflared-linux-amd64"
  echo "$cloudflared_sha256  dist/stage/cloudflared" | sha256sum -c --quiet -
fi
cp wsl/Dockerfile wsl/build-root.sh wsl/trim.sh dist/stage/
sudo docker build -t booksanywhere-system dist/stage
container=$(sudo docker create booksanywhere-system true)
sudo docker export "$container" > dist/stage/system.tar
sudo docker rm "$container" >/dev/null
printf '{"installed_bytes": %s}\n' "$(stat -c %s dist/stage/system.tar)" > dist/bundle/bundle.json
rm -f dist/bundle/system.tar.gz   # from versions before 0.2.2; everything in bundle/ goes into the installer
echo "Compressing. This takes a minute or two…"
xz -T4 -9e --lzma2=dict=64MiB -c dist/stage/system.tar > dist/bundle/system.tar.xz
tar --exclude=__pycache__ --owner=0 --group=0 --mode=a+rX -cf dist/bundle/server.tar anywhere
ls -lh dist/bundle

echo "==> 2/3 The Windows installer and the Linux packages"
sudo docker run --rm -i \
  -v "$PWD:/workspace/repo" \
  -v afa-target:/workspace/target \
  -v afa-cargo-registry:/usr/local/cargo/registry \
  -v afa-xwin:/home/dev/.cache/cargo-xwin \
  -v afa-tauri:/home/dev/.cache/tauri \
  "$image" bash -s <<'IN'
set -euo pipefail
cd /workspace/repo/desktop
[ -f src-tauri/icons/icon.ico ] || cargo tauri icon ../anywhere/web/icon-512.png
rustup target add x86_64-pc-windows-msvc
# The Windows SDK and NSIS tools are downloaded on the first run, so a slow network can break it.
for try in 1 2 3; do
  cargo tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis </dev/null && break
  [ "$try" = 3 ] && exit 1
  echo "Build attempt $try failed. Trying again…"
  sleep 10
done
version=$(sed -n 's/^version = "\(.*\)"/\1/p' src-tauri/Cargo.toml)
mkdir -p "../dist/$version"
cp "/workspace/target/x86_64-pc-windows-msvc/release/bundle/nsis/BooksAnywhere_${version}_x64-setup.exe" \
  "../dist/$version/booksanywhere_${version}_x64-setup.exe"
# The AppImage tools are downloaded on the first run. They are AppImages too, which can't be mounted in Docker.
export APPIMAGE_EXTRACT_AND_RUN=1
cargo tauri build --bundles deb,appimage </dev/null
cp "/workspace/target/release/bundle/deb/BooksAnywhere_${version}_amd64.deb" \
  "../dist/$version/booksanywhere_${version}_amd64.deb"
cp "/workspace/target/release/bundle/appimage/BooksAnywhere_${version}_amd64.AppImage" \
  "../dist/$version/booksanywhere_${version}_amd64.AppImage"
IN

echo "==> 3/3 Checksums"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' desktop/src-tauri/Cargo.toml)
cd "dist/$version"
sha256sum -- *.exe *.deb *.AppImage > SHA256SUMS.txt
ls -lh

cd ../..
echo "==> Cleaning up: only the two newest builds stay"
rm -f dist/stage/system.tar
find dist -mindepth 1 -maxdepth 1 -type d -name '[0-9]*' | sort -V | head -n -2 | while read -r old; do
  echo "Removing $old"
  rm -r -- "$old"
done
sudo docker image prune -f --filter label=project=booksanywhere-system >/dev/null   # earlier, now unnamed copies
echo "Done."
