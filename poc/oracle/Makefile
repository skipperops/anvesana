# Anvesana Phase 2 P0 oracle container (T01).
#
# The host side is POSIX shell + Docker only. Python runs inside the
# container, never on the host. In the Docker Sandboxes development
# environment the agent user may need passwordless sudo to reach the Docker
# socket, so DOCKER is auto-detected as "docker" or "sudo docker".

SHELL := /bin/sh
ROOT := $(abspath $(dir $(lastword $(MAKEFILE_LIST))))
IMAGE ?= anvesana-oracle:t01
DOCKER ?= $(shell if docker info >/dev/null 2>&1; then echo docker; elif sudo -n docker info >/dev/null 2>&1; then echo sudo docker; else echo docker; fi)

RUN_FLAGS := --rm \
	--network none \
	--read-only \
	--tmpfs /work:rw,size=64m,mode=1777,noexec,nosuid,nodev \
	--user 65534:65534 \
	--pids-limit 128 \
	--memory 512m \
	--cpus 1 \
	--cap-drop ALL \
	--security-opt no-new-privileges \
	--workdir /work \
	-v "$(ROOT)/tests/fixtures:/fixtures:ro"

VERSIONS_TMP := /tmp/anvesana-oracle-versions.json

.PHONY: all build versions selftest isolation-test determinism-test clean

all: build versions selftest isolation-test determinism-test

build:
	$(DOCKER) build --pull=false -t $(IMAGE) $(ROOT)

versions: build
	@$(DOCKER) run $(RUN_FLAGS) $(IMAGE) --versions > $(VERSIONS_TMP)
	@cat $(VERSIONS_TMP)
	@diff -u $(ROOT)/versions.lock.json $(VERSIONS_TMP)

selftest: build
	@$(DOCKER) run $(RUN_FLAGS) --entrypoint /usr/bin/python3 $(IMAGE) /opt/oracle/tests/selftest.py

isolation-test: build
	@$(DOCKER) run $(RUN_FLAGS) --entrypoint /usr/bin/python3 $(IMAGE) /opt/oracle/tests/isolation_test.py

determinism-test: build
	@$(DOCKER) run $(RUN_FLAGS) --entrypoint /usr/bin/python3 $(IMAGE) /opt/oracle/tests/determinism_test.py

clean:
	-$(DOCKER) image rm -f $(IMAGE)
