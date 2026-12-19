#!/usr/bin/env bash
# Makes the .deb and .rpm of rustypad from a release build (target/release/rustypad), with nfpm and
# packaging/nfpm.yaml: rustypad-linux-<name>.deb and .rpm in the current folder. nfpm is downloaded
# from its GitHub release (the version and checksums below) unless NFPM names one already there.
# The menu entry comes from rp-app's desktop_entry example, built with the same release profile.
# Run from the repository's root; the release workflow and CI's Linux job use it.
#
#   scripts/linux_packages.sh VERSION x86_64|aarch64
set -euo pipefail
version=$1
name=$2
nfpm_version=2.49.2
case "$name" in
  x86_64) arch=amd64 nfpm_arch=x86_64 sum=494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15 ;;
  aarch64) arch=arm64 nfpm_arch=arm64 sum=c8fbda66464c76d0dff238ac6edbca5d818c14b333a10611f7dd9a492b7cefde ;;
  *) echo "unknown architecture: $name" >&2; exit 1 ;;
esac

mkdir -p packaging/out
nfpm=${NFPM:-}
if [ -z "$nfpm" ]; then
  curl -fsSL -o packaging/out/nfpm.tar.gz \
    "https://github.com/goreleaser/nfpm/releases/download/v$nfpm_version/nfpm_${nfpm_version}_Linux_$nfpm_arch.tar.gz"
  echo "$sum  packaging/out/nfpm.tar.gz" | sha256sum -c --quiet -
  tar -xzf packaging/out/nfpm.tar.gz -C packaging/out nfpm
  nfpm=packaging/out/nfpm
fi

cargo run --release --locked -q -p rp-app --example desktop_entry -- /usr/bin/rustypad >packaging/out/rustypad.desktop
export VERSION=$version ARCH=$arch
"$nfpm" package -f packaging/nfpm.yaml -p deb -t "rustypad-linux-$name.deb"
"$nfpm" package -f packaging/nfpm.yaml -p rpm -t "rustypad-linux-$name.rpm"
