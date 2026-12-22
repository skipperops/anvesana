# Anvesana Phase 2 P0 oracle container (T01).
#
# The base image and Debian archive snapshot are pinned deliberately. Do not
# replace them with floating tags or the current deb.debian.org archive.
FROM debian:13-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979

LABEL org.opencontainers.image.title="Anvesana oracle" \
      org.opencontainers.image.description="Pinned reference tools for Anvesana PoC oracles; CI-only, never shipped" \
      org.opencontainers.image.source="https://github.com/skipperops/anvesana"

ARG DEBIAN_SNAPSHOT=20261220T000000Z

# The snapshot is served over HTTP here so the build does not depend on the
# base image carrying a CA bundle. The runtime container has no network.
RUN printf 'deb [trusted=yes] http://snapshot.debian.org/archive/debian/%s trixie main\n' "$DEBIAN_SNAPSHOT" > /etc/apt/sources.list \
    && rm -f /etc/apt/sources.list.d/* \
    && apt-get -o Acquire::Check-Valid-Until=false update \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        dash=0.5.12-12 \
        bash=5.2.37-2+b10 \
        coreutils=9.7-3 \
        grep=3.11-4 \
        sed=4.9-2+deb13u1 \
        findutils=4.10.0-3 \
        gawk=1:5.2.1-2+b1 \
        original-awk=2025-01-16-1 \
        python3=3.13.5-1 \
    && rm -rf /var/lib/apt/lists/* /var/cache/apt/archives/*

COPY oracle_run.py /opt/oracle/oracle_run.py
COPY tests /opt/oracle/tests

RUN chmod 0755 /opt/oracle/oracle_run.py /opt/oracle/tests/*.py \
    && mkdir -p /fixtures /work \
    && chmod 0755 /fixtures /work

ENV LC_ALL=C \
    TZ=UTC \
    PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    HOME=/work

WORKDIR /work
USER 65534:65534

ENTRYPOINT ["/usr/bin/python3", "/opt/oracle/oracle_run.py"]
