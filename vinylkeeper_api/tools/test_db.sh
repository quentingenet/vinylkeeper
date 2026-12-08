#!/usr/bin/env bash
# Starts a throwaway PostgreSQL 17 for the tests on 127.0.0.1:55432 and migrates it with Alembic.
# Then run the tests with:
#   TEST_DATABASE_URL=postgresql://test:test@127.0.0.1:55432/vinylkeeper_test cargo test
# Remove the database with: podman rm -f vk-rust-test-db
# With TEST_DB_EXTERNAL=1 (CI) the database already runs and is only migrated.
set -euo pipefail

TOOLS_DIR="$(cd "$(dirname "$0")" && pwd)"
BACK_DIR="$(cd "$TOOLS_DIR/../../vinylkeeper_back" && pwd)"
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

# Alembic imports the app, which refuses to start without every setting. Each value is a dummy,
# none comes from production. APP_ENV=record matches no .env file.
MIGRATION_ENV=(
    APP_ENV=record
    DATABASE_URL="postgresql://test:test@127.0.0.1:$TEST_DB_PORT/vinylkeeper_test"
    DATABASE_USERNAME=test DATABASE_PASSWORD=test DATABASE_HOST=127.0.0.1
    DATABASE_PORT=$TEST_DB_PORT DATABASE_NAME=vinylkeeper_test
    DB_POOL_SIZE=2 DB_MAX_OVERFLOW=3 DB_POOL_TIMEOUT=7 DB_POOL_RECYCLE=600
    DB_STATEMENT_TIMEOUT=4000 DB_LOCK_TIMEOUT=1000
    ALGORITHM=RS256 ACCESS_TOKEN_EXPIRE_MINUTES=20 REFRESH_TOKEN_EXPIRE_MINUTES=1440
    RESET_TOKEN_EXPIRE_MINUTES=10 COOKIE_DOMAIN=example.org ALLOWED_ORIGINS=https://example.org
    EMAIL_ADMIN=admin@example.org SMTP_SERVER=127.0.0.1 SMTP_PORT=9 SMTP_USERNAME=x
    SMTP_PASSWORD=x SMTP_FROM_ADDRESS=noreply@example.org FRONTEND_URL=https://example.org
    DISCOGS_API_URL=http://127.0.0.1:9 DISCOGS_API_KEY=x USER_AGENT=VinylKeeper-tests
    IMAGE_CACHE_LIFETIME_SECONDS=345600 PRICE_MAX_AGE_DAYS=3 PRICE_REFRESH_INTERVAL_DAYS=5
)
cd "$BACK_DIR"
env "${MIGRATION_ENV[@]}" poetry run alembic upgrade head
