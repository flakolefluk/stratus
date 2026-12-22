SHELL := /bin/bash
export PATH := $(HOME)/.cargo/bin:$(HOME)/.laravel/bin:$(PATH)
CARGO ?= $(HOME)/.cargo/bin/cargo
KUBECTL ?= kubectl
HELM ?= helm

.PHONY: help test fmt clippy check check-light check-heavy dev cluster helm-lint chart-check yaml install install-local hosts hosts-check backup-control-plane load-fleet capacity-plan upgrade-rehearsal upgrade-rehearsal-host ghcr-rehearsal dr-rehearsal release-dry-run docs-site docs-check clean

help:
	@echo "Stratus — common targets"
	@echo "  make test        Run the dependency-free domain tests"
	@echo "  make fmt         Format the domain crate (heavy crates are excluded)"
	@echo "  make check       Run fmt + clippy + test on the domain crate"
	@echo "  make dev         Create a kind cluster and install the dev dependencies"
	@echo "  make cluster     Create a k3d cluster (requires k3d)"
	@echo "  make helm-lint   Lint the Helm chart (requires helm)"
	@echo "  make docs-site   Build the versioned docs site and changelog under dist/docs"
	@echo "  make docs-check  Run the docs site tests and reproducible link check"
	@echo "  make secret-scan Scan tracked files for committed secrets (writes dist/secret-scan.json)"
	@echo "  make chart-check Render and validate chart variants (requires helm)"
	@echo "  make yaml        Parse all YAML files with Ruby"
	@echo "  make install     Print the k3s install command"
	@echo "  make install-local  Install a second release from locally built images"
	@echo "  make hosts       Add siren.local hostnames to /etc/hosts (sudo)"
	@echo "  make hosts-check Report whether the hostnames resolve"
	@echo "  make backup-control-plane  Dump the control-plane Postgres (see scripts/backup-control-plane.sh)"
	@echo "  make upgrade-rehearsal  Rehearse a v0.1 -> v0.2 chart/upgrade on kind"
	@echo "  make upgrade-rehearsal-host  Rehearse a v0.1 -> v0.2 upgrade on a real host"
	@echo "  make ghcr-rehearsal  Verify and install the published GHCR release on kind"
	@echo "  make dr-rehearsal  Rehearse disaster recovery on a second kind cluster + Zot"
	@echo "  make release-dry-run  Rehearse a tagged release against a throwaway local Zot repo"
	@echo "  make load-fleet  Rehearse a simulated agent fleet against the live API"
	@echo "  make capacity-plan  Report live cluster workload and Postgres capacity"

test:
	$(CARGO) test --manifest-path crates/domain/Cargo.toml --offline

fmt:
	$(CARGO) fmt --manifest-path crates/domain/Cargo.toml -- --check

clippy:
	$(CARGO) clippy --manifest-path crates/domain/Cargo.toml --offline -- -D warnings

check: fmt clippy test

ci:
	bash scripts/ci-local.sh

check-light:
	$(CARGO) check --manifest-path apps/cli/Cargo.toml
	$(CARGO) check --manifest-path apps/mcp/Cargo.toml
	$(CARGO) check --manifest-path services/gateway/Cargo.toml
	$(CARGO) test --manifest-path services/gateway/Cargo.toml

check-heavy:
	$(CARGO) clippy --manifest-path apps/control-plane/Cargo.toml -- -D warnings
	$(CARGO) test --manifest-path apps/control-plane/Cargo.toml --lib
	$(CARGO) clippy --manifest-path services/operator/Cargo.toml -- -D warnings
	$(CARGO) test --manifest-path services/operator/Cargo.toml

dev:
	bash scripts/dev.sh

dev-stop:
	bash scripts/dev.sh --stop

cluster:
	k3d cluster create stratus --agents 1 --port "8080:80@loadbalancer" --port "8443:443@loadbalancer"

provider-release:
	python3 scripts/provider-release.py --version $(VERSION) --output dist/provider

sbom:
	python3 scripts/sbom.py --check

secret-scan:
	python3 scripts/secret-scan.py --output dist/secret-scan.json

docs-site:
	python3 scripts/docs-site.py --output dist/docs \
		--archive dist/stratus-docs-$$(ruby -ryaml -e 'puts YAML.load_file("deploy/helm/stratus/Chart.yaml")["version"]').tar.gz

docs-check:
	python3 scripts/test-docs-site.py
	python3 scripts/docs-site.py --check

chart-publish:
	bash scripts/chart-publish.sh

chart-sign:
	bash scripts/chart-sign.sh

doctor:
	bash scripts/dev-check.sh

preflight:
	bash scripts/preflight.sh

helm-lint:
	$(HELM) lint deploy/helm/stratus
	$(HELM) lint deploy/helm/gateway

chart-check:
	bash scripts/chart-check.sh

yaml:
	ruby -e 'require "yaml"; files = Dir.glob("{deploy/compose,deploy/dev/kind,deploy/helm/stratus/crds,packages}/**/*.{yaml,yml}").reject { |f| f.include?("node_modules") } + ["deploy/helm/stratus/values.yaml"]; files.each { |f| YAML.load_file(f); puts "ok #{f}" }'

hosts:
	./scripts/dev-hosts.sh --apply

hosts-check:
	./scripts/dev-hosts.sh

install-local:
	STRATUS_BIN_DIR=$${STRATUS_BIN_DIR:-/tmp} ./scripts/install-local-release.sh

backup-control-plane:
	./scripts/backup-control-plane.sh backup

upgrade-rehearsal:
	./scripts/rehearse-upgrade.sh

upgrade-rehearsal-host:
	./scripts/rehearse-upgrade-host.sh

ghcr-rehearsal:
	./scripts/rehearse-ghcr-install.sh

dr-rehearsal:
	./scripts/rehearse-disaster-recovery.sh

release-dry-run:
	./scripts/release-dry-run.sh

load-fleet:
	STRATUS_TOKEN="$${STRATUS_TOKEN:-$$(cat /tmp/stratus-token 2>/dev/null)}" \
		python3 scripts/fleet-rehearsal.py --base-url "$${STRATUS_API_URL:-http://127.0.0.1:8000}"

capacity-plan:
	STRATUS_TOKEN="$${STRATUS_TOKEN:-$$(cat /tmp/stratus-token 2>/dev/null)}" \
		python3 scripts/capacity-plan.py --base-url "$${STRATUS_API_URL:-http://127.0.0.1:8000}" $(ARGS)

install:
	@echo "curl -sfL https://get.k3s.io | sh -"
	@echo "helm install stratus oci://ghcr.io/flakolefluk/stratus/charts/stratus -n stratus-system --create-namespace --set domain=apps.example.com --set secrets.dashboardPassword=..."

clean:
	$(CARGO) clean --manifest-path crates/domain/Cargo.toml
