#!/bin/sh
# Run the full T02 corpus pipeline into OUT using the pinned T01 image.
# Host Python is never used; every Python stage runs inside the container.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
OUT=${1:?usage: pipeline.sh OUT_DIR}
IMAGE=${IMAGE:-anvesana-oracle:t01}

if docker info >/dev/null 2>&1; then
  DOCKER=docker
elif sudo -n docker info >/dev/null 2>&1; then
  DOCKER="sudo -n docker"
else
  echo "pipeline.sh: Docker daemon is unavailable" >&2
  exit 1
fi

mkdir -p "$OUT"
chmod 777 "$OUT"

run_py() {
  if [ "$DOCKER" = "docker" ]; then
    docker run --rm \
      --network none --read-only \
      --tmpfs /work:rw,size=64m,mode=1777,noexec,nosuid,nodev \
      --user 65534:65534 --pids-limit 128 --memory 512m --cpus 1 \
      --cap-drop ALL --security-opt no-new-privileges --workdir /work \
      --entrypoint /usr/bin/python3 "$@"
  else
    sudo -n docker run --rm \
      --network none --read-only \
      --tmpfs /work:rw,size=64m,mode=1777,noexec,nosuid,nodev \
      --user 65534:65534 --pids-limit 128 --memory 512m --cpus 1 \
      --cap-drop ALL --security-opt no-new-privileges --workdir /work \
      --entrypoint /usr/bin/python3 "$@"
  fi
}

# Stage 1: deterministic fixtures, stdin files, and oracle jobs.
run_py -v "$ROOT:/source:ro" -v "$OUT:/out:rw" "$IMAGE" /source/prepare.py

# Stage 2: run every pinned oracle tool inside the isolated container.
# Results are captured on the host so the container keeps a read-only job
# mount and writable state only in the tmpfs /work directory.
run_py \
  -v "$OUT/fixtures:/fixtures:ro" \
  -v "$OUT:/jobs:ro" \
  -v "$ROOT/oracle_batch.py:/opt/corpus/oracle_batch.py:ro" \
  "$IMAGE" /opt/corpus/oracle_batch.py /jobs/jobs.json > "$OUT/results.json"

# Stage 3: freeze catalogs, composition table, and hashes.
run_py -v "$ROOT:/source:ro" -v "$OUT:/out:rw" "$IMAGE" /source/finalize.py

# Stage 4: verify the frozen output against all T02 rules.
run_py -v "$ROOT:/source:ro" -v "$OUT:/out:ro" "$IMAGE" /source/verify.py
