#!/bin/sh
# Remove a temporary corpus output directory whose files were created by the
# container user 65534. A short container running as the same user clears the
# contents; the host shell then removes the empty directory. No host Python
# is used.
set -eu

dir=${1:?usage: cleanup.sh DIR}
[ -d "$dir" ] || exit 0

IMAGE=${IMAGE:-anvesana-oracle:t01}

if docker info >/dev/null 2>&1; then
  DOCKER=docker
elif sudo -n docker info >/dev/null 2>&1; then
  DOCKER="sudo -n docker"
else
  rm -rf "$dir"
  exit 0
fi

$DOCKER run --rm \
  --network none --read-only \
  --user 65534:65534 \
  --pids-limit 64 --memory 256m --cpus 1 \
  --cap-drop ALL --security-opt no-new-privileges \
  --entrypoint /usr/bin/find \
  -v "$dir:/cleanup:rw" \
  "$IMAGE" /cleanup -mindepth 1 -delete
rmdir "$dir"
