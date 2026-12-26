#!/usr/bin/env bash
# Tries the packages in an empty Debian without network: install, start, back, remove.
#   test.sh <dist folder> [out folder for pictures]
# Needs podman or docker and an image that is on this computer already (IMAGE, default debian:trixie-slim).
set -euo pipefail
dist=$(realpath "${1:?test.sh <dist folder>}"); image=${IMAGE:-docker.io/library/debian:trixie-slim}
deb=$(ls "$dist"/*.deb | head -1); tarball=$(ls "$dist"/composer-*-linux-*.tar.gz | head -1)
(cd "$dist" && sha256sum -c SHA256SUMS)
name=c4composer-package-test-$$
run() { docker run --rm --pull=never --name "$name" --network none -v "$dist:/dist:ro" "$image" sh -ec "$1"; }
run "
  dpkg -i /dist/$(basename "$deb") >/dev/null
  c4composer --help | head -3
  test -x /opt/c4composer/app/composer-app
  echo '--- libraries that are not found, with the ones from the package:'
  cd /opt/c4composer/app; p=\$(ls -d \$PWD/lib/* | tr '\n' ':')
  for f in composer-app lib/*/*; do LD_LIBRARY_PATH=\$p ldd \$f | grep 'not found' && exit 1; done; echo none
  dpkg -r c4composer >/dev/null; test ! -e /opt/c4composer && echo removed
"
run "cd /tmp && tar xzf /dist/$(basename "$tarball") && ./composer-*/composer --help | head -1"
echo "packages ok"
