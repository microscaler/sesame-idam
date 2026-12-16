# Sesame-IDAM justfile
# Repo layout: 6 services split by access pattern for independent scaling.
# In-cluster HTTP: all Services listen on :8080 (ClusterIP). Tilt optional host PF:
#   identity-login-service   — 8101:8080 (login, register, social, OTP)
#   identity-session-service — 8105:8080 (refresh, OIDC, JWKS)
#   identity-user-mgmt-service, authz-core, api-keys, org-mgmt — ClusterIP only
# OpenAPI specs: openapi/{identity-login-service,identity-session-service,identity-user-mgmt-service,authz-core,api-keys,org-mgmt}/openapi.yaml
# Consumes shared BRRTRouter tooling (brrtrouter-gen) for codegen, lint, serve.
# Set BRRTRouter_DIR if BRRTRouter is not a sibling repo (e.g. export BRRTRouter_DIR=/path/to/BRRTRouter).

set shell := ["bash", "-uc"]

set dotenv-load := true

# BRRTRouter repo path (sibling of seasame-idam)
# Override with: BRRTRouter_DIR=/path/to/BRRTRouter just lint-openapi
brrtrouter_dir := "../BRRTRouter"

# microscaler-supabase side-clone (for Supabase stack)
# Override with: SUPABASE_DIR=/path/to/microscaler-supabase just supabase-apply
supabase_dir := "../microscaler-supabase"

shared_k8s_root := "../shared-gitops-k8s-cluster"
shared_k8s_kubeconfig := shared_k8s_root + "/kubeconfig/shared-k8s.yaml"

# OpenAPI spec paths (6 services split by access pattern)
spec_identity_login     := "openapi/idam/identity-login-service/openapi.yaml"
spec_identity_session   := "openapi/idam/identity-session-service/openapi.yaml"
spec_identity_user_mgmt := "openapi/idam/identity-user-mgmt-service/openapi.yaml"
spec_authz_core         := "openapi/idam/authz-core/openapi.yaml"
spec_api_keys           := "openapi/idam/api-keys/openapi.yaml"
spec_org_mgmt           := "openapi/idam/org-mgmt/openapi.yaml"
spec_dns_probe          := "openapi/idam/dns-probe/openapi.yaml"
spec_saml_verifier      := "openapi/idam/saml-verifier/openapi.yaml"

# Output dirs for brrtrouter-gen (gen crates live under each microservice)
out_identity_login      := "microservices/idam/identity-login-service/gen"
out_identity_session    := "microservices/idam/identity-session-service/gen"
out_identity_user_mgmt  := "microservices/idam/identity-user-mgmt-service/gen"
out_authz_core          := "microservices/idam/authz-core/gen"
out_api_keys            := "microservices/idam/api-keys/gen"
out_org_mgmt            := "microservices/idam/org-mgmt/gen"
out_dns_probe           := "microservices/idam/dns-probe/gen"
out_saml_verifier       := "microservices/saml-verifier/gen"
# Default recipe to display help
default:
  @just --list --unsorted

# =============================================================================
# Database / Test Environment Variables
# =============================================================================
# Local dev: postgres forwarded to localhost:5432 (see `just port-forward`)
# DB_HOST, DB_PORT (default 5432), DB_NAME (default sesame_idam)

# Port config (same env-var pattern as lifeguard)
LIFEGUARD_PG_PORT := env_var_or_default("LIFEGUARD_PG_PORT", "5432")
LIFEGUARD_REPLICA_PORT := env_var_or_default("LIFEGUARD_REPLICA_PORT", "6544")
LIFEGUARD_REDIS_PORT := env_var_or_default("LIFEGUARD_REDIS_PORT", "6545")
LIFEGUARD_REPLICA2_PORT := env_var_or_default("LIFEGUARD_REPLICA2_PORT", "6546")

# Primary URL for app code + migrate CLIs (same as TEST_DATABASE_URL for Kind)
DATABASE_URL := TEST_DATABASE_URL

# Test env vars: matches lifeguard's nextest-test recipe env export pattern
TEST_DATABASE_URL := "postgres://sesame_idam:***@127.0.0.1:" + LIFEGUARD_PG_PORT + "/sesame_idam"
TEST_REPLICA_URL := "postgres://sesame_idam:***@127.0.0.1:" + LIFEGUARD_REPLICA_PORT + "/sesame_idam"
TEST_REDIS_URL := "redis://127.0.0.1:" + LIFEGUARD_REDIS_PORT

# =============================================================================
# Testing (nextest)
# =============================================================================
# Plain `cargo test` does **not** match what CI / this repo calls the "workspace suite": it ignores
# `cargo nextest`, `microservices/.config/nextest.toml` (timeouts, shared-Postgres and Mailpit test groups), and the filters below.
#
# Nextest quick reference:
#   nt / nextest-test     — workspace nextest; excludes db_integration_suite binary (fast loop)
#   nt-workspace          — CI-parity workspace (all members except db_integration_suite binary)
#   nt-db-suite           — serial DB integration tests only (shared Postgres safe)
#   nt-complete           — nextest-test then nt-db-suite (typical local: all workspace members)
#   nt-ci-parity / nt-full — nt-workspace then nt-db-suite (matches CI)
#   nt-verbose            — same as nt but with --no-capture (full stdout/stderr)
#   nt-unit               — unit tests only (same filter as nextest-test)
#
# Coverage ladder (pick one path):
#   • Fast loop (~`just nt`):                    `just nt` or `just nextest-test`
#   • CI workspace step only:                    `just nt-workspace`
#   • Serial DB integration (`db_integration_suite`): `just nt-db-suite`
#   • Typical "all Rust tests" locally:           `just nt-complete` (= nt + nt-db-suite)
#   • **Full CI parity** (workspace + db suite): `just nt-ci-parity` or `just nt-full`

# Library unit tests only (`cargo test --lib`). For broad coverage use `just nt`, `just nt-complete`, or `just nt-ci-parity`.
test: test-unit

# Run unit tests
test-unit:
    @echo "🧪 Running unit tests..."
    @DATABASE_URL={{DATABASE_URL}} TEST_DATABASE_URL={{TEST_DATABASE_URL}} TEST_REPLICA_URL={{TEST_REPLICA_URL}} TEST_REDIS_URL={{TEST_REDIS_URL}} cargo test --manifest-path microservices/Cargo.toml --lib --no-fail-fast

# Run unit tests with output
test-unit-verbose:
    @echo "🧪 Running unit tests (verbose)..."
    @DATABASE_URL={{DATABASE_URL}} TEST_DATABASE_URL={{TEST_DATABASE_URL}} TEST_REPLICA_URL={{TEST_REPLICA_URL}} TEST_REDIS_URL={{TEST_REDIS_URL}} cargo test --manifest-path microservices/Cargo.toml --lib -- --nocapture --no-fail-fast

# Workspace nextest: excludes db_integration_suite for speed (use nt-db-suite / nt-complete).
# Note: db_integration_suite is safe in parallel with other *packages* — nextest test-group `lifeguard-shared-postgres`
# serializes tests inside that binary only (see microservices/.config/nextest.toml).
nextest-test:
    @echo "🧪 Running tests with nextest (excluding DB-heavy integration binaries)..."
    @DATABASE_URL={{DATABASE_URL}} TEST_DATABASE_URL={{TEST_DATABASE_URL}} TEST_REPLICA_URL={{TEST_REPLICA_URL}} TEST_REDIS_URL={{TEST_REDIS_URL}} cargo nextest run --manifest-path microservices/Cargo.toml --workspace --all-features --fail-fast --retries 1

alias nt := nextest-test

# Broadest automated suite aligned with CI (workspace including db_integration_suite).
alias nt-full := nt-ci-parity

# CI-parity workspace nextest (same filter as .github/workflows/ci.yaml "Run workspace tests").
# Includes all members; requires DATABASE_URL.
nt-workspace:
    @echo "🧪 Running workspace nextest (CI selection: all members)..."
    @DATABASE_URL={{DATABASE_URL}} TEST_DATABASE_URL={{TEST_DATABASE_URL}} TEST_REPLICA_URL={{TEST_REPLICA_URL}} TEST_REDIS_URL={{TEST_REDIS_URL}} cargo nextest run --manifest-path microservices/Cargo.toml --workspace --all-features --profile ci

# Run tests with nextest (no capture - passes through stdout/stderr directly)
nt-verbose:
    @echo "🧪 Running tests with nextest (no capture - full output)..."
    @DATABASE_URL={{DATABASE_URL}} TEST_DATABASE_URL={{TEST_DATABASE_URL}} TEST_REPLICA_URL={{TEST_REPLICA_URL}} TEST_REDIS_URL={{TEST_REDIS_URL}} cargo nextest run --manifest-path microservices/Cargo.toml --workspace --all-features --no-capture

# Same as `nt-workspace` (alias for discoverability)
nt-ci:
    @just nt-workspace

# Run unit tests only with nextest (same selection as nextest-test)
nt-unit:
    @echo "🧪 Running unit tests only with nextest (same selection as nextest-test)..."
    @DATABASE_URL={{DATABASE_URL}} TEST_DATABASE_URL={{TEST_DATABASE_URL}} TEST_REPLICA_URL={{TEST_REPLICA_URL}} TEST_REDIS_URL={{TEST_REDIS_URL}} cargo nextest run --manifest-path microservices/Cargo.toml --workspace --all-features --fail-fast --retries 1

# DB integration suite: serial (shared Postgres safe).
nt-db-suite:
    @echo "🧪 Running DB integration tests (serial profile)..."
    @DATABASE_URL={{DATABASE_URL}} TEST_DATABASE_URL={{TEST_DATABASE_URL}} TEST_REPLICA_URL={{TEST_REPLICA_URL}} TEST_REDIS_URL={{TEST_REDIS_URL}} cargo nextest run --manifest-path microservices/Cargo.toml --workspace --all-features --profile db-serial

alias nt-db := nt-db-suite
# Same as `nt-db-suite` (CI step name / copy-paste alias)
alias db-integration-suite := nt-db-suite

# Verbose output for db suite only
nt-db-suite-verbose:
    @echo "🧪 Running DB integration tests (serial, no-capture)..."
    @DATABASE_URL={{DATABASE_URL}} TEST_DATABASE_URL={{TEST_DATABASE_URL}} TEST_REPLICA_URL={{TEST_REPLICA_URL}} TEST_REDIS_URL={{TEST_REDIS_URL}} cargo nextest run --manifest-path microservices/Cargo.toml --workspace --all-features --profile db-serial --no-capture

# Typical local run: fast workspace (no cluster integration crate) + serial DB suite
nt-complete: nextest-test nt-db-suite
    @echo "✅ Workspace + db_integration_suite complete."

# Matches CI order: workspace nextest + serial db_integration_suite
nt-ci-parity: nt-workspace nt-db-suite
    @echo "✅ CI-parity test run complete (workspace + db_integration_suite)."

# Run integration tests with nextest
nt-integration:
    @echo "🧪 Running integration tests with nextest..."
    @echo "⚠️  Note: These tests require a running database connection"
    @DATABASE_URL={{DATABASE_URL}} TEST_DATABASE_URL={{TEST_DATABASE_URL}} TEST_REPLICA_URL={{TEST_REPLICA_URL}} TEST_REDIS_URL={{TEST_REDIS_URL}} cargo nextest run --manifest-path microservices/Cargo.toml --workspace --all-features

# Live tests (live_*, #[ignore]d): hit the running dev stack (api./id./auth.sesameidentity.dev.local). Never in CI.
test-live:
    cargo nextest run --manifest-path microservices/Cargo.toml --workspace --run-ignored only -E 'test(/::live_/)' --no-fail-fast

# Run tests with standard cargo (fallback)
test-cargo:
    @echo "🧪 Running tests with cargo..."
    @DATABASE_URL={{DATABASE_URL}} TEST_DATABASE_URL={{TEST_DATABASE_URL}} TEST_REPLICA_URL={{TEST_REPLICA_URL}} TEST_REDIS_URL={{TEST_REDIS_URL}} cargo test --manifest-path microservices/Cargo.toml --all -- --nocapture

# =============================================================================
# Code Coverage (LLVM)
# =============================================================================
# Uses `cargo-llvm-cov` (LLVM-based coverage, replaced `cargo-tarpaulin`).
# Replaces: `cargo-tarpaulin` — faster, more accurate, better HTML reports.
#
# Coverage ladder:
#   • `just test-coverage`       — generate LCOV + HTML reports
#   • `just test-coverage-open`  — open HTML report in browser
#   • `just test-coverage-check` — check against minimum threshold (60%)
#
# CI enforces 60% minimum coverage (set via `MIN_COVERAGE` env var).
# Target is 80% — aim for this as more tests are added.
#
# Install: rustup component add llvm-tools-preview && cargo install cargo-llvm-cov

# Run tests with LLVM coverage
test-coverage:
    @echo "🧪 Running tests with LLVM coverage..."
    @echo "📦 Installing cargo-llvm-cov if needed..."
    @cargo install cargo-llvm-cov --locked 2>/dev/null || true
    @echo "🔍 Generating coverage report..."
    @cd microservices && cargo llvm-cov --all-features --workspace --lcov --output-path ../../lcov.info
    @cd microservices && cargo llvm-cov --all-features --workspace --html --output-dir ../target/llvm-cov/html
    @echo "✅ Coverage report generated:"
    @echo "   📊 HTML: target/llvm-cov/html/index.html"
    @echo "   📄 LCOV: lcov.info"
    @cd microservices && cargo llvm-cov --all-features --workspace --summary-only

# Open coverage report in browser
test-coverage-open:
    @echo "🌐 Opening coverage report..."
    @open target/llvm-cov/html/index.html || xdg-open target/llvm-cov/html/index.html || echo "Please open target/llvm-cov/html/index.html manually"

# Check coverage meets minimum (60%). Target is 80%.
test-coverage-check:
    @echo "📊 Checking test coverage (minimum 60%, target 80%)..."
    @cd microservices && cargo llvm-cov --all-features --workspace --summary-only
    @COVERAGE=$$(cd microservices && cargo llvm-cov --all-features --workspace --summary-only | grep -oP '[0-9]+%' | head -1 | tr -d '%'); \
    MIN_COVERAGE=$${MIN_COVERAGE:-60}; \
    if [ "$$COVERAGE" -lt "$$MIN_COVERAGE" ]; then \
        echo "❌ Coverage $$COVERAGE% is below minimum $$MIN_COVERAGE%"; \
        exit 1; \
    else \
        echo "✅ Coverage $$COVERAGE% meets minimum $$MIN_COVERAGE%"; \
    fi

# =============================================================================
# Tooling (.venv and sesame CLI) — same guard rails as RERP
# =============================================================================
# Run `just init` once before first use of lint/format/qa/install-hooks.

# Create tooling/.venv and install sesame-idam-tooling [dev]. Idempotent.
init:
  #!/usr/bin/env bash
  set -euo pipefail
  echo "🐍 Setting up tooling .venv..."
  if [ ! -d tooling/.venv ]; then
    python3 -m venv tooling/.venv
  fi
  tooling/.venv/bin/pip install --upgrade pip
  tooling/.venv/bin/pip install -e ./tooling[dev]
  echo "✅ Tooling .venv ready. Use: tooling/.venv/bin/sesame or add tooling/.venv/bin to PATH"

# Rebuild tooling (pip install -e) after source changes. Run `just init` first.
build-tooling:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d tooling/.venv ]; then
    echo "❌ tooling/.venv not found. Run: just init"
    exit 1
  fi
  echo "🔨 Rebuilding tooling..."
  tooling/.venv/bin/pip install -e ./tooling[dev]
  echo "✅ Tooling rebuilt"

# Start an interactive shell with tooling/.venv activated (exit to leave).
venv:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d tooling/.venv ]; then
    echo "❌ tooling/.venv not found. Run: just init"
    exit 1
  fi
  echo "Shell with tooling/.venv activated (exit to leave)..."
  exec bash -c "source tooling/.venv/bin/activate && exec bash -i"

# Run ruff check on tooling (same rules as RERP). Run `just init` first.
lint:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d tooling/.venv ]; then
    echo "❌ tooling/.venv not found. Run: just init"
    exit 1
  fi
  tooling/.venv/bin/ruff check tooling/

# Format tooling with ruff. Run `just init` first.
format:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d tooling/.venv ]; then
    echo "❌ tooling/.venv not found. Run: just init"
    exit 1
  fi
  tooling/.venv/bin/ruff format tooling/

# Check tooling is formatted (CI). Run `just init` first.
format-check:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d tooling/.venv ]; then
    echo "❌ tooling/.venv not found. Run: just init"
    exit 1
  fi
  tooling/.venv/bin/ruff format tooling/ --check

# Full QA: lint + format-check + tooling tests. Run before commit or demo.
qa:
  #!/usr/bin/env bash
  set -euo pipefail
  just lint
  just format-check
  tooling/.venv/bin/pytest tooling/tests -v --tb=short

# Auto-fix fixable ruff rules (including unsafe). Run `just init` first.
lint-fix:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d tooling/.venv ]; then
    echo "❌ tooling/.venv not found. Run: just init"
    exit 1
  fi
  tooling/.venv/bin/ruff check tooling/ --fix --unsafe-fixes

# Install pre-commit hooks (qa, check-empty-print). Run `just init` first.
install-hooks:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d tooling/.venv ]; then
    echo "❌ tooling/.venv not found. Run: just init"
    exit 1
  fi
  tooling/.venv/bin/pre-commit install
  echo "✅ Pre-commit hooks installed"

# Find and remove unused imports in tooling (F401). Run `just init` first.
lint-unused-imports:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d tooling/.venv ]; then
    echo "❌ tooling/.venv not found. Run: just init"
    exit 1
  fi
  echo "🔍 Checking for unused imports (F401) in tooling..."
  tooling/.venv/bin/ruff check tooling/ --select F401 --fix

# =============================================================================
# Development Environment (shared-k8s + Tilt) — same DX as RERP
# =============================================================================
# Run `just init` before first dev-up so sesame tilt setup-kind-registry is available.

# Generate the shared Ed25519 JWT signing key and apply it as the
# sesame-idam-jwt-signing Secret. identity-login-service signs with it;
# identity-session-service publishes its public half in JWKS. Re-run to rotate
# (then restart both services).
jwt-signing-secret:
  cd microservices && cargo run -q -p sesame-common --bin sesame_keygen | kubectl apply -f -

# Start development environment (shared-k8s cluster; owned by shared-gitops-k8s-cluster).
# Platform infra (postgres, postgres-meta, parquet-lake) lives in namespace data
# from shared-gitops-k8s-cluster. Sesame-IDAM adds Redis in namespace sesame-idam.
dev-up:
  #!/usr/bin/env bash
  set -euo pipefail
  export KUBECONFIG="$(realpath {{shared_k8s_kubeconfig}})"
  echo "🚀 Starting Sesame-IDAM development environment..."
  if [ ! -d tooling/.venv ]; then
    echo "❌ tooling/.venv not found. Run: just init"
    exit 1
  fi

  echo "📦 Checking shared-k8s cluster..."
  if [[ ! -f "${KUBECONFIG}" ]]; then
    echo "[FAIL] shared-k8s kubeconfig missing."
    echo "  Create it: cd {{shared_k8s_root}} && just cluster-create"
    exit 1
  fi
  (cd "{{shared_k8s_root}}" && just check-ready) || exit 1

  echo "📦 Configuring local registry mirror (localhost:5001 → MetalLB)..."
  (cd "{{shared_k8s_root}}" && just registry-configure-host) 2>/dev/null || \
    tooling/.venv/bin/sesame tilt setup-kind-registry

  if ! kubectl get svc -n data minio >/dev/null 2>&1; then
    echo "Platform Tilt not up — starting shared-k8s platform..."
    (cd "{{shared_k8s_root}}" && just systemd-tilt-up) || true
  fi

  echo "⏳ Waiting for cluster to be ready..."
  kubectl wait --for=condition=Ready nodes --all --timeout=300s

  # Create sesame-idam namespace (Tilt does not manage it)
  echo "📁 Creating sesame-idam namespace..."
  kubectl apply -f k8s/microservices/namespace.yaml

  # Shared JWT signing key: login signs with it, session publishes it in JWKS.
  # Without it both services fall back to mismatched ephemeral keys and every
  # protected route 401s (kid not in JWKS). Create once; rotate explicitly
  # with `just jwt-signing-secret`.
  if ! kubectl get secret -n sesame-idam sesame-idam-jwt-signing >/dev/null 2>&1; then
    echo "🔑 Provisioning shared JWT signing key Secret (sesame-idam-jwt-signing)..."
    just jwt-signing-secret
  else
    echo "🔑 JWT signing Secret already present."
  fi

  echo "💾 Creating PersistentVolumes (monitoring PVs; data stack is shared-k8s)..."
  tooling/.venv/bin/sesame tilt setup-persistent-volumes || true

  echo "📦 Creating data dir on host for PVs (if using extraMounts)..."
  mkdir -p /tmp/sesame-idam-data/prometheus /tmp/sesame-idam-data/grafana

  echo "📦 Apply Supabase stack once: just supabase-apply (then start Tilt)"
  echo "🎯 Starting Sesame-IDAM Tilt via systemd (port 10351)..."
  systemctl --user start tilt-sesame-idam.service
  for i in $(seq 1 60); do
    if curl -sf http://localhost:10351/api/v1/info >/dev/null 2>&1; then
      echo "Tilt is ready at http://0.0.0.0:10351"
      exit 0
    fi
    sleep 2
  done
  echo "WARNING: Tilt did not become ready within 2 minutes"
  exit 1

# Stop Sesame-IDAM Tilt only (cluster owned by shared-gitops-k8s-cluster; registry left running)
dev-down:
  #!/usr/bin/env bash
  set -euo pipefail
  echo "🛑 Stopping Sesame-IDAM development environment..."
  systemctl --user stop tilt-sesame-idam.service || true
  echo "✅ Development environment stopped"
  echo "   (shared-k8s cluster unchanged — owned by shared-gitops-k8s-cluster.)"

# Stop development environment and remove the local registry
dev-down-full: dev-down
  @echo "🗑️ Removing local registry..."
  @docker stop kind-registry 2>/dev/null || true
  @docker rm kind-registry 2>/dev/null || true
  @echo "✅ Registry removed"

# Setup development environment (Tilt-based; cluster and namespace must exist)
setup:
  @tooling/.venv/bin/sesame tilt setup-kind-registry
  @tooling/.venv/bin/sesame tilt setup-persistent-volumes || true

# Teardown (add --remove-images, --remove-volumes as needed when sesame tilt teardown exists)
teardown:
  @echo "Run: just dev-down (and optionally just dev-down-full)"

# Start services with Tilt (cluster and namespace must exist; see dev-up)
up:
  @echo "Starting all services with Tilt..."
  @tilt up --host=0.0.0.0 --port=10351

# Start with Kind (cluster and namespace must exist)
up-k8s:
  @kubectl apply -f k8s/microservices/namespace.yaml 2>/dev/null || true
  @echo "Starting all services with Tilt (Kubernetes mode)..."
  @tilt up --host=0.0.0.0 --port=10351 -- --use-kind

# Stop Tilt
down:
  @tilt down --port 10351

# Show cluster and service status (shared-k8s cluster)
status:
  #!/usr/bin/env bash
  set -euo pipefail
  export KUBECONFIG="$(realpath {{shared_k8s_kubeconfig}} 2>/dev/null || echo {{shared_k8s_kubeconfig}})"
  echo "Cluster status:"
  echo "  Current context: $(kubectl config current-context 2>/dev/null)"
  (cd "{{shared_k8s_root}}" && just check-ready) 2>/dev/null || echo "  shared-k8s not ready — cd {{shared_k8s_root}} && just infra-up"
  echo ""
  echo "Pods (sesame-idam):"
  kubectl get pods -n sesame-idam 2>/dev/null || echo "Namespace not found (run dev-up first)"
  echo ""
  echo "Services:"
  kubectl get svc -n sesame-idam 2>/dev/null || echo "No services found"

# Apply Supabase stack from microscaler-supabase (side-clone). Run before tilt up.
# Creates namespace data, postgres, postgres-meta, etc. Requires: just dev-up (cluster) first.
supabase-apply:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{supabase_dir}}" ]; then
    echo "❌ microscaler-supabase not found at {{supabase_dir}}. Clone as sibling or set SUPABASE_DIR."
    exit 1
  fi
  echo "📦 Applying Supabase stack (overlay seasame-idam)..."
  cd "{{supabase_dir}}" && kubectl apply -k k8s/overlays/seasame-idam
  echo "✅ Supabase stack applied (namespace: data). Run tilt up then just port-forward for postgres + redis."

# Port-forward PostgreSQL and Redis (both shared platform instances in namespace data). Run after tilt up.
port-forward:
  #!/usr/bin/env bash
  set -euo pipefail
  echo "Setting up port forwards..."
  kubectl port-forward -n data svc/postgres 5432:5432 &
  kubectl port-forward -n data svc/redis 6379:6379 &
  echo "Port forwards: postgres 5432 (data), redis 6379 (data). Press Ctrl+C to stop."
  wait

# =============================================================================
# Workspace (Cargo)
# =============================================================================

# Check workspace (no members yet; validates Cargo.toml)
check:
  cargo check --workspace

# Lint workspace (clippy with pedantic mode, JSF-aligned thresholds from clippy.toml)
# Excludes gen/ crates — they are auto-generated by brrtrouter-gen and cannot be linted.
# Lints the impl crates + database + migrator (strict: -D warnings).
# sesame-common is linted separately via lint-common (Phase 1: warn) until its
# pedantic backlog (~380 findings, mostly missing `# Errors` docs) is cleared.
# .github/workflows/pr.yml runs the same command (with --locked) as the "clippy (pedantic)" gate: change both together.
lint-rust:
    @echo "🔍 Linting Rust workspace..."
    @cd microservices && cargo clippy --all-targets --all-features --no-deps \
      -p sesame_idam_database \
      -p sesame_idam_migrator \
      -p sesame_idam_identity_login_service \
      -p sesame_idam_identity_session_service \
      -p sesame_idam_identity_user_mgmt_service \
      -p sesame_idam_authz_core \
      -p sesame_idam_api_keys \
      -p sesame_idam_org_mgmt \
      -- -D warnings -W clippy::pedantic

# Phase 1 (warn) pedantic lint for the shared common crate. Promote to
# -D warnings (and fold into lint-rust) once the pedantic backlog is cleared.
lint-common:
    @echo "🔍 Linting sesame-common (Phase 1: warnings only)..."
    @cd microservices && cargo clippy --all-targets --all-features --no-deps \
      -p sesame-common \
      -- -W clippy::pedantic

# When microservices/gen are added: cargo build --release --workspace
# build:
#   cargo build --release --workspace

# =============================================================================
# BRRTRouter codegen (shared tooling)
# =============================================================================
# BRRTRouter codegen (shared tooling)
# =============================================================================

# Regenerate all 6 services from OpenAPI
gen: gen-identity-login gen-identity-session gen-identity-user-mgmt gen-authz-core gen-api-keys gen-org-mgmt gen-dns-probe gen-saml-verifier

# Regenerate dns-probe (DoH lookups for domain verification) gen crate
gen-dns-probe:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR or clone BRRTRouter as a sibling."
    exit 1
  fi
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- generate \
    --spec "$(cd - >/dev/null && pwd)/{{spec_dns_probe}}" \
    --output "$(cd - >/dev/null && pwd)/{{out_dns_probe}}" \
    --package-name sesame_idam_dns_probe_gen \
    --force
  echo "✅ Generated {{out_dns_probe}}"

# Regenerate saml-verifier gen crate (its own workspace, ADR-014 §4a)
gen-saml-verifier:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR or clone BRRTRouter as a sibling."
    exit 1
  fi
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- generate \
    --spec "$(cd - >/dev/null && pwd)/{{spec_saml_verifier}}" \
    --output "$(cd - >/dev/null && pwd)/{{out_saml_verifier}}" \
    --package-name sesame_saml_verifier_gen \
    --force
  echo "✅ Generated {{out_saml_verifier}}"

# Regenerate identity-login-service (login, register, social, OTP) gen crate
gen-identity-login:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR or clone BRRTRouter as a sibling."
    exit 1
  fi
  echo "🔨 Generating identity-login-service from {{spec_identity_login}}..."
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- generate \
    --spec "$(cd - >/dev/null && pwd)/{{spec_identity_login}}" \
    --output "$(cd - >/dev/null && pwd)/{{out_identity_login}}" \
    --package-name sesame_idam_identity_login_service_gen \
    --force
  echo "✅ Generated {{out_identity_login}}"

# Regenerate identity-session-service (refresh, OIDC, JWKS) gen crate
gen-identity-session:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR or clone BRRTRouter as a sibling."
    exit 1
  fi
  echo "🔨 Generating identity-session-service from {{spec_identity_session}}..."
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- generate \
    --spec "$(cd - >/dev/null && pwd)/{{spec_identity_session}}" \
    --output "$(cd - >/dev/null && pwd)/{{out_identity_session}}" \
    --package-name sesame_idam_identity_session_service_gen \
    --force
  echo "✅ Generated {{out_identity_session}}"

# Regenerate identity-user-mgmt-service (user CRUD, MFA, email/phone) gen crate
gen-identity-user-mgmt:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR or clone BRRTRouter as a sibling."
    exit 1
  fi
  echo "🔨 Generating identity-user-mgmt-service from {{spec_identity_user_mgmt}}..."
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- generate \
    --spec "$(cd - >/dev/null && pwd)/{{spec_identity_user_mgmt}}" \
    --output "$(cd - >/dev/null && pwd)/{{out_identity_user_mgmt}}" \
    --package-name sesame_idam_identity_user_mgmt_service_gen \
    --force
  echo "✅ Generated {{out_identity_user_mgmt}}"

# Regenerate authz-core (per-request authorization checks) gen crate
gen-authz-core:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR or clone BRRTRouter as a sibling."
    exit 1
  fi
  echo "🔨 Generating authz-core from {{spec_authz_core}}..."
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- generate \
    --spec "$(cd - >/dev/null && pwd)/{{spec_authz_core}}" \
    --output "$(cd - >/dev/null && pwd)/{{out_authz_core}}" \
    --package-name sesame_idam_authz_core_gen \
    --force
  echo "✅ Generated {{out_authz_core}}"

# Regenerate api-keys (M2M key management/validation) gen crate
gen-api-keys:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR or clone BRRTRouter as a sibling."
    exit 1
  fi
  echo "🔨 Generating api-keys from {{spec_api_keys}}..."
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- generate \
    --spec "$(cd - >/dev/null && pwd)/{{spec_api_keys}}" \
    --output "$(cd - >/dev/null && pwd)/{{out_api_keys}}" \
    --package-name sesame_idam_api_keys_gen \
    --force
  echo "✅ Generated {{out_api_keys}}"

# Regenerate org-mgmt (org lifecycle & SSO admin) gen crate
gen-org-mgmt:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR or clone BRRTRouter as a sibling."
    exit 1
  fi
  echo "🔨 Generating org-mgmt from {{spec_org_mgmt}}..."
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- generate \
    --spec "$(cd - >/dev/null && pwd)/{{spec_org_mgmt}}" \
    --output "$(cd - >/dev/null && pwd)/{{out_org_mgmt}}" \
    --package-name sesame_idam_org_mgmt_gen \
    --force
  echo "✅ Generated {{out_org_mgmt}}"

# Lint all 6 OpenAPI specs
lint-openapi: lint-openapi-identity-login lint-openapi-identity-session lint-openapi-identity-user-mgmt lint-openapi-authz-core lint-openapi-api-keys lint-openapi-org-mgmt

lint-openapi-identity-login:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR."
    exit 1
  fi
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- lint --spec "$(cd - >/dev/null && pwd)/{{spec_identity_login}}" --fail-on-error

lint-openapi-identity-session:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR."
    exit 1
  fi
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- lint --spec "$(cd - >/dev/null && pwd)/{{spec_identity_session}}" --fail-on-error

lint-openapi-identity-user-mgmt:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR."
    exit 1
  fi
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- lint --spec "$(cd - >/dev/null && pwd)/{{spec_identity_user_mgmt}}" --fail-on-error

lint-openapi-authz-core:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR."
    exit 1
  fi
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- lint --spec "$(cd - >/dev/null && pwd)/{{spec_authz_core}}" --fail-on-error

lint-openapi-api-keys:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR."
    exit 1
  fi
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- lint --spec "$(cd - >/dev/null && pwd)/{{spec_api_keys}}" --fail-on-error

lint-openapi-org-mgmt:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR."
    exit 1
  fi
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- lint --spec "$(cd - >/dev/null && pwd)/{{spec_org_mgmt}}" --fail-on-error

# Serve identity-login-service API with echo handlers (host PF 8101:8080 when using Tilt)
# Usage: just serve-identity-login [addr]
serve-identity-login addr="0.0.0.0:8080":
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR."
    exit 1
  fi
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- serve \
    --spec "$(cd - >/dev/null && pwd)/{{spec_identity_login}}" \
    --addr {{addr}}

# Serve identity-session-service API with echo handlers (host PF 8105:8080 when using Tilt)
# Usage: just serve-identity-session [addr]
serve-identity-session addr="0.0.0.0:8080":
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR."
    exit 1
  fi
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- serve \
    --spec "$(cd - >/dev/null && pwd)/{{spec_identity_session}}" \
    --addr {{addr}}

# Serve identity-user-mgmt-service API with echo handlers (for local try-out;
# in-cluster the service is ClusterIP :8080 — pass addr to override)
# Usage: just serve-identity-user-mgmt [addr]
serve-identity-user-mgmt addr="0.0.0.0:8080":
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR."
    exit 1
  fi
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- serve \
    --spec "$(cd - >/dev/null && pwd)/{{spec_identity_user_mgmt}}" \
    --addr {{addr}}

# Serve authz-core API with echo handlers (for local try-out;
# in-cluster the service is ClusterIP :8080 — pass addr to override)
# Usage: just serve-authz-core [addr]
serve-authz-core addr="0.0.0.0:8080":
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR."
    exit 1
  fi
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- serve \
    --spec "$(cd - >/dev/null && pwd)/{{spec_authz_core}}" \
    --addr {{addr}}

# Serve api-keys API with echo handlers (for local try-out;
# in-cluster the service is ClusterIP :8080 — pass addr to override)
# Usage: just serve-api-keys [addr]
serve-api-keys addr="0.0.0.0:8080":
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR."
    exit 1
  fi
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- serve \
    --spec "$(cd - >/dev/null && pwd)/{{spec_api_keys}}" \
    --addr {{addr}}

# Serve org-mgmt API with echo handlers (for local try-out;
# in-cluster the service is ClusterIP :8080 — pass addr to override)
# Usage: just serve-org-mgmt [addr]
serve-org-mgmt addr="0.0.0.0:8080":
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR."
    exit 1
  fi
  cd "{{brrtrouter_dir}}" && cargo run --bin brrtrouter-gen -- serve \
    --spec "$(cd - >/dev/null && pwd)/{{spec_org_mgmt}}" \
    --addr {{addr}}

# =============================================================================
# Sync specs from BRRTRouter canonical (optional)
# =============================================================================
# Copy canonical OpenAPI from BRRTRouter into this repo (e.g. after upstream changes).
# Then review diff and commit.
#
# Note: These sync only the identity and access-management canonicals.
# After syncing, you MUST manually split the merged spec into the 4 service
# directories (identity-auth, authz-core, api-keys, org-mgmt).
sync-specs-from-brrtrouter:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ ! -d "{{brrtrouter_dir}}" ]; then
    echo "❌ BRRTRouter not found at {{brrtrouter_dir}}. Set BRRTRouter_DIR."
    exit 1
  fi
  echo "⚠️  After syncing, manually split into 6 service directories:"
  echo "   1. Split identity login/registration/OTP → openapi/identity-login-service/"
  echo "   2. Split refresh/OIDC/JWKS → openapi/identity-session-service/"
  echo "   3. Split user CRUD/MFA/email-phone → openapi/identity-user-mgmt-service/"
  echo "   4. Extract /authz/principals/*, /authz/authorize → openapi/authz-core/"
  echo "   5. Extract /api-keys/* → openapi/api-keys/"
  echo "   6. Extract /organizations/*, /applications/* → openapi/org-mgmt/"
  echo "   7. Run: just lint-openapi"

# =============================================================================
# Deployment secrets (Flux / SOPS on ms02)
# =============================================================================

# Print dotenv for sesame-idam-jwt-signing (redirect to jwt-signing.secrets.env, then sops --encrypt).
jwt-signing-material:
  cd microservices/idam/common && cargo run --example print_jwt_signing_env

# =============================================================================
# Systemd Service Management (tilt-sesame-idam)
# =============================================================================
# The Tilt service is managed via systemd user units:
#   ~/.config/systemd/user/tilt-sesame-idam.service
#
# Usage:
#   just tilt-up     — start the Tilt systemd service (or use: systemctl --user start tilt-sesame-idam)
#   just tilt-down   — stop the Tilt systemd service (or use: systemctl --user stop tilt-sesame-idam)
#   just tilt-log    — tail the Tilt service journal (or use: journalctl --user -u tilt-sesame-idam -f)
#   just tilt-status — check Tilt service status (or use: systemctl --user status tilt-sesame-idam)

# Start Tilt via systemd (loads on login via WantedBy=default.target)
tilt-up:
  @echo "Starting sesame-idam Tilt via systemd..."
  @systemctl --user start tilt-sesame-idam.service
  @sleep 2
  @echo "Tilt UI: http://localhost:10351"

# Stop Tilt via systemd
tilt-down:
  @echo "Stopping sesame-idam Tilt via systemd..."
  @systemctl --user stop tilt-sesame-idam.service
  @pkill -f "tilt up" 2>/dev/null || true
  @echo "Tilt stopped"

# Tail Tilt service logs
tilt-log:
  @journalctl --user -u tilt-sesame-idam.service -f

# Check Tilt service status
tilt-status:
  @systemctl --user status tilt-sesame-idam.service

# Reload systemd after unit file changes (e.g. editing the .service file)
tilt-reload:
  @echo "Reloading systemd user daemon..."
  @systemctl --user daemon-reload
  @echo "Done — Tilt unit reloaded"

# =============================================================================
# Signing keys (ADR-006)
# =============================================================================

# Emit an ADR-006 shared signing KEYSET Secret (n keys; extras backdated as
# grace keys). With a path, writes + sops-encrypts IN PLACE at that path (must
# match the .sops.yaml *.secret.yaml rule) — no plaintext survives; without a
# path, prints to stdout for inspection.
#   just keyset-secret                                            # stdout
#   just keyset-secret 2 deployment-configuration/profiles/dev/sesame-idam/idam/runtime/signing-keyset.secret.yaml
keyset-secret n="1" out="":
  #!/usr/bin/env bash
  set -euo pipefail
  cd microservices
  if [ -n "{{out}}" ]; then
    cargo run -q -p sesame-common --bin sesame_keygen keyset {{n}} --out "../{{out}}" --sops
  else
    cargo run -q -p sesame-common --bin sesame_keygen keyset {{n}}
  fi

# =============================================================================
# Database reseed (Gate B5 — disposable identities, known clean state)
# =============================================================================

# Wipe + reseed the CLUSTER store (data/postgres-primary, database sesame_idam):
# drop schema, re-apply migrations (apply_order.txt) + demo seeds
# (seed_order.txt), re-grant DML. Destructive by design — sample users only.
reseed:
  RESEED_CONFIRM=yes RESEED_TARGET=kubectl ./scripts/reseed-db.sh

# Same, against a standalone container (default e2e-sesame-pg / root / sesame),
# e.g. the build host's e2e Postgres. See docs/e2e-database.md.
reseed-e2e:
  RESEED_CONFIRM=yes RESEED_TARGET=docker ./scripts/reseed-db.sh

# Trigger a Tilt manual resource (migrations, db-init, service rebuild, BDD, etc.).
# Examples:
#   just tilt-trigger sesame-idam-apply-migrations
#   just tilt-trigger build-identity-login-service && just tilt-trigger copy-identity-login-service && just tilt-trigger docker-identity-login-service && just tilt-trigger identity-login-service
# Requires tilt-sesame-idam.service running (just tilt-up). Set KUBECONFIG for shared-k8s.
tilt-trigger resource:
  @tilt trigger {{resource}} --port 10351

# Fail on an endpoint declaring `security: []` without an x-public-reason.
#
# `security: []` is not "inherit the default" — it is explicit NO
# AUTHENTICATION, and it silently overrides the document-level block. All 11
# authz-core operations carried it unnoticed until an unrelated audit
# (docs/FINDING-2026-07-25-authz-core-unauthenticated.md), by which point the
# GDPR DSAR export in user-mgmt was reachable by anyone too.
#
# Public is sometimes correct. The failure was that "correct" and "forgotten"
# looked identical in the file. This makes them different.
lint-public-endpoints:
    @python3 scripts/lint-public-endpoints.py
