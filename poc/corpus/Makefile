# Anvesana Phase 2 P0 corpus generation (T02).
#
# All Python runs inside the pinned T01 oracle container. The host side is
# POSIX shell + Docker + GNU Make only. Generated fixtures and frozen
# catalogs are installed under this directory for review and CI.

SHELL := /bin/sh
ROOT := $(abspath $(dir $(lastword $(MAKEFILE_LIST))))
IMAGE ?= anvesana-oracle:t01
DOCKER ?= $(shell if docker info >/dev/null 2>&1; then echo docker; elif sudo -n docker info >/dev/null 2>&1; then echo sudo docker; else echo docker; fi)

.PHONY: all build generate verify determinism clean

all: build generate verify determinism

build:
	$(DOCKER) build --pull=false -t $(IMAGE) $(ROOT)/../oracle

generate:
	@set -eu; \
	out=$$(mktemp -d /tmp/anvesana-corpus-XXXXXX); \
	trap 'sh "$(ROOT)/cleanup.sh" "$$out"' EXIT; \
	sh "$(ROOT)/pipeline.sh" "$$out"; \
	rm -rf "$(ROOT)/fixtures" "$(ROOT)/catalog"; \
	cp -R "$$out/fixtures" "$(ROOT)/fixtures"; \
	cp -R "$$out/catalog" "$(ROOT)/catalog"; \
	echo "installed fixtures and catalog under $(ROOT)"

verify:
	@$(DOCKER) run --rm \
		--network none --read-only \
		--tmpfs /work:rw,size=64m,mode=1777,noexec,nosuid,nodev \
		--user 65534:65534 --pids-limit 128 --memory 512m --cpus 1 \
		--cap-drop ALL --security-opt no-new-privileges --workdir /work \
		--entrypoint /usr/bin/python3 \
		-v "$(ROOT):/corpus:ro" \
		-e CORPUS_SOURCE=/corpus -e CORPUS_OUT=/corpus \
		$(IMAGE) /corpus/verify.py

determinism:
	@set -eu; \
	out1=$$(mktemp -d /tmp/anvesana-corpus-det1-XXXXXX); \
	out2=$$(mktemp -d /tmp/anvesana-corpus-det2-XXXXXX); \
	trap 'sh "$(ROOT)/cleanup.sh" "$$out1"; sh "$(ROOT)/cleanup.sh" "$$out2"' EXIT; \
	sh "$(ROOT)/pipeline.sh" "$$out1"; \
	sh "$(ROOT)/pipeline.sh" "$$out2"; \
	diff -r "$$out1/fixtures" "$$out2/fixtures"; \
	diff -r "$$out1/catalog" "$$out2/catalog"; \
	echo "determinism OK: two same-seed runs are byte-identical"

clean:
	rm -rf "$(ROOT)/fixtures" "$(ROOT)/catalog"
