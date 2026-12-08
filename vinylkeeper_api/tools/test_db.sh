#!/usr/bin/env bash
# Starts a throwaway PostgreSQL 17 for the tests on 127.0.0.1:55432 and migrates it with the
# migrations of migrations/ (vinylkeeper-api migrate).
# Then run the tests with:
#   TEST_DATABASE_URL=postgresql://test:test@127.0.0.1:55432/vinylkeeper_test cargo test
# Remove the database with: podman rm -f vk-rust-test-db
# With TEST_DB_EXTERNAL=1 (CI) the database already runs and is only migrated.
set -euo pipefail

TOOLS_DIR="$(cd "$(dirname "$0")" && pwd)"
TEST_DB_NAME=vk-rust-test-db
TEST_DB_PORT=55432

if [[ -z "${TEST_DB_EXTERNAL:-}" ]]; then
    if ! podman container exists "$TEST_DB_NAME"; then
        podman run -d --name "$TEST_DB_NAME" \
            -e POSTGRES_USER=test -e POSTGRES_PASSWORD=test -e POSTGRES_DB=vinylkeeper_test \
            -p "127.0.0.1:$TEST_DB_PORT:5432" docker.io/library/postgres:17 >/dev/null
    fi
    podman start "$TEST_DB_NAME" >/dev/null
    until podman exec "$TEST_DB_NAME" pg_isready -U test -d vinylkeeper_test >/dev/null 2>&1; do sleep 1; done
fi

# The migrations of migrations/, run by the API binary with DATABASE_URL only
cd "$TOOLS_DIR/.."
DATABASE_URL="postgresql://test:test@127.0.0.1:$TEST_DB_PORT/vinylkeeper_test" \
    cargo run -q -p vinylkeeper-api -- migrate
