#!/usr/bin/env bash
set -Eeuo pipefail
umask 077

export PATH="/usr/lib/postgresql/19/bin:/usr/local/bin:$PATH"

: "${PORT:=6410}"
: "${POSTGRES_USER:=lauwk}"
: "${POSTGRES_DB:=lauwk}"
: "${POSTGRES_PORT:=5432}"
: "${REDIS_PORT:=6379}"
: "${DATA_DIR:=/home/container/.lauwk}"
: "${RUST_LOG:=lauwk=info,tower_http=info}"

PGDATA="${PGDATA:-${DATA_DIR}/postgres}"
REDIS_DIR="${REDIS_DIR:-${DATA_DIR}/redis}"
APP_PASSWORD_FILE="${DATA_DIR}/.postgres_password"
ADMIN_PASSWORD_FILE="${DATA_DIR}/.postgres_superuser_password"

for name in "$POSTGRES_USER" "$POSTGRES_DB"; do
  if [[ ! "$name" =~ ^[a-zA-Z_][a-zA-Z0-9_]{0,62}$ ]]; then
    echo "Invalid PostgreSQL identifier: $name" >&2
    exit 1
  fi
done
if [[ "$POSTGRES_USER" == "postgres" || "$POSTGRES_DB" == "postgres" ]]; then
  echo "POSTGRES_USER and POSTGRES_DB must not use the reserved name 'postgres'." >&2
  exit 1
fi

generate_password() {
  od -An -N32 -tx1 /dev/urandom | tr -d ' \n'
}

validate_password() {
  if [[ ! "$1" =~ ^[a-zA-Z0-9._~-]{16,128}$ ]]; then
    echo "PostgreSQL passwords must be 16-128 URL-safe characters (letters, digits, . _ ~ -)." >&2
    exit 1
  fi
}

store_secret() {
  printf '%s' "$2" > "$1"
  chmod 0600 "$1"
}

mkdir -p "$DATA_DIR" "$PGDATA" "$REDIS_DIR" /run/postgresql
chown root:root "$DATA_DIR"
chmod 0755 "$DATA_DIR"
chown -R postgres:postgres "$PGDATA"
chown -R redis:redis "$REDIS_DIR"
chmod 0700 "$PGDATA" "$REDIS_DIR"
chown postgres:postgres /run/postgresql
chmod 2770 /run/postgresql

LEGACY_CLUSTER=0
if [[ ! -s "$PGDATA/PG_VERSION" ]]; then
  POSTGRES_PASSWORD="${POSTGRES_PASSWORD:-$(generate_password)}"
  POSTGRES_SUPERUSER_PASSWORD="${POSTGRES_SUPERUSER_PASSWORD:-$(generate_password)}"
  validate_password "$POSTGRES_PASSWORD"
  validate_password "$POSTGRES_SUPERUSER_PASSWORD"
  store_secret "$APP_PASSWORD_FILE" "$POSTGRES_PASSWORD"
  store_secret "$ADMIN_PASSWORD_FILE" "$POSTGRES_SUPERUSER_PASSWORD"

  install -o postgres -g postgres -m 0600 /dev/null /run/lauwk-pg-password
  printf '%s\n' "$POSTGRES_SUPERUSER_PASSWORD" > /run/lauwk-pg-password
  gosu postgres initdb -D "$PGDATA" --username=postgres \
    --pwfile=/run/lauwk-pg-password --auth-local=scram-sha-256 --auth-host=scram-sha-256
  rm -f /run/lauwk-pg-password

  ADMIN_USER=postgres
  ADMIN_PASSWORD="$POSTGRES_SUPERUSER_PASSWORD"
else
  if [[ -s "$APP_PASSWORD_FILE" ]]; then
    STORED_PASSWORD="$(cat "$APP_PASSWORD_FILE")"
    if [[ -n "${POSTGRES_PASSWORD:-}" && "$POSTGRES_PASSWORD" != "$STORED_PASSWORD" ]]; then
      echo "POSTGRES_PASSWORD differs from the password stored for the application role." >&2
      exit 1
    fi
    POSTGRES_PASSWORD="$STORED_PASSWORD"
  elif [[ -n "${POSTGRES_PASSWORD:-}" ]]; then
    validate_password "$POSTGRES_PASSWORD"
    store_secret "$APP_PASSWORD_FILE" "$POSTGRES_PASSWORD"
  else
    echo "Existing PostgreSQL data has no application password file. Set POSTGRES_PASSWORD explicitly." >&2
    exit 1
  fi
  validate_password "$POSTGRES_PASSWORD"

  if [[ -s "$ADMIN_PASSWORD_FILE" ]]; then
    STORED_ADMIN_PASSWORD="$(cat "$ADMIN_PASSWORD_FILE")"
    if [[ -n "${POSTGRES_SUPERUSER_PASSWORD:-}" && "$POSTGRES_SUPERUSER_PASSWORD" != "$STORED_ADMIN_PASSWORD" ]]; then
      echo "POSTGRES_SUPERUSER_PASSWORD differs from the password stored for the PostgreSQL administrator." >&2
      exit 1
    fi
    POSTGRES_SUPERUSER_PASSWORD="$STORED_ADMIN_PASSWORD"
    ADMIN_USER=postgres
    ADMIN_PASSWORD="$POSTGRES_SUPERUSER_PASSWORD"
  else
    # Migrate volumes created by the earlier image, where the application role was the initdb superuser.
    POSTGRES_SUPERUSER_PASSWORD="${POSTGRES_SUPERUSER_PASSWORD:-$(generate_password)}"
    validate_password "$POSTGRES_SUPERUSER_PASSWORD"
    store_secret "$ADMIN_PASSWORD_FILE" "$POSTGRES_SUPERUSER_PASSWORD"
    ADMIN_USER="$POSTGRES_USER"
    ADMIN_PASSWORD="$POSTGRES_PASSWORD"
    LEGACY_CLUSTER=1
  fi
fi

gosu postgres postgres -D "$PGDATA" \
  -c "listen_addresses=127.0.0.1" \
  -c "port=$POSTGRES_PORT" \
  -c "unix_socket_directories=/run/postgresql" \
  -c "password_encryption=scram-sha-256" &
PG_PID=$!

shutdown() {
  local code="${1:-0}"
  trap - TERM INT
  kill -TERM "${APP_PID:-}" "${REDIS_PID:-}" "$PG_PID" 2>/dev/null || true
  wait "${APP_PID:-}" 2>/dev/null || true
  wait "${REDIS_PID:-}" 2>/dev/null || true
  wait "$PG_PID" 2>/dev/null || true
  exit "$code"
}
trap 'shutdown 0' TERM INT

for _ in $(seq 1 60); do
  if pg_isready -h 127.0.0.1 -p "$POSTGRES_PORT" -U "$ADMIN_USER" -d postgres >/dev/null 2>&1; then
    break
  fi
  if ! kill -0 "$PG_PID" 2>/dev/null; then
    echo "PostgreSQL exited during startup." >&2
    wait "$PG_PID" || true
    exit 1
  fi
  sleep 1
done
if ! pg_isready -h 127.0.0.1 -p "$POSTGRES_PORT" -U "$ADMIN_USER" -d postgres >/dev/null 2>&1; then
  echo "PostgreSQL did not become ready in time." >&2
  exit 1
fi

admin_psql() {
  PGPASSWORD="$ADMIN_PASSWORD" gosu postgres psql \
    -h 127.0.0.1 -p "$POSTGRES_PORT" -U "$ADMIN_USER" -d postgres \
    -v ON_ERROR_STOP=1 "$@"
}

if [[ "$LEGACY_CLUSTER" == "0" && "$ADMIN_USER" == "postgres" ]]; then
  if ! PGPASSWORD="$ADMIN_PASSWORD" gosu postgres psql \
    -h 127.0.0.1 -p "$POSTGRES_PORT" -U postgres -d postgres \
    -tAc "SELECT 1 FROM pg_roles WHERE rolname = 'postgres'" | grep -q 1; then
    # Recover an interrupted migration from the former application-superuser layout.
    ADMIN_USER="$POSTGRES_USER"
    ADMIN_PASSWORD="$POSTGRES_PASSWORD"
    LEGACY_CLUSTER=1
  fi
fi

if [[ "$LEGACY_CLUSTER" == "1" ]]; then
  if admin_psql -tAc "SELECT 1 FROM pg_roles WHERE rolname = 'postgres'" | grep -q 1; then
    admin_psql -c "ALTER ROLE postgres WITH LOGIN SUPERUSER PASSWORD '$POSTGRES_SUPERUSER_PASSWORD'"
  else
    admin_psql -c "CREATE ROLE postgres WITH LOGIN SUPERUSER PASSWORD '$POSTGRES_SUPERUSER_PASSWORD'"
  fi
  admin_psql -c "ALTER ROLE \"$POSTGRES_USER\" WITH NOSUPERUSER NOCREATEDB NOCREATEROLE"
  ADMIN_USER=postgres
  ADMIN_PASSWORD="$POSTGRES_SUPERUSER_PASSWORD"
fi

if ! admin_psql -tAc "SELECT 1 FROM pg_roles WHERE rolname = '$POSTGRES_USER'" | grep -q 1; then
  admin_psql -c "CREATE ROLE \"$POSTGRES_USER\" LOGIN PASSWORD '$POSTGRES_PASSWORD' NOSUPERUSER NOCREATEDB NOCREATEROLE"
fi
admin_psql -c "ALTER ROLE \"$POSTGRES_USER\" WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE"

if ! admin_psql -tAc "SELECT 1 FROM pg_database WHERE datname = '$POSTGRES_DB'" | grep -q 1; then
  PGPASSWORD="$ADMIN_PASSWORD" gosu postgres createdb -h 127.0.0.1 -p "$POSTGRES_PORT" \
    -U "$ADMIN_USER" --owner="$POSTGRES_USER" "$POSTGRES_DB"
fi

gosu redis redis-server \
  --bind 127.0.0.1 \
  --protected-mode yes \
  --port "$REDIS_PORT" \
  --dir "$REDIS_DIR" \
  --appendonly yes \
  --daemonize no &
REDIS_PID=$!

for _ in $(seq 1 30); do
  if redis-cli -h 127.0.0.1 -p "$REDIS_PORT" ping 2>/dev/null | grep -q PONG; then
    break
  fi
  if ! kill -0 "$REDIS_PID" 2>/dev/null; then
    echo "Redis exited during startup." >&2
    wait "$REDIS_PID" || true
    exit 1
  fi
  sleep 1
done
if ! redis-cli -h 127.0.0.1 -p "$REDIS_PORT" ping 2>/dev/null | grep -q PONG; then
  echo "Redis did not become ready in time." >&2
  exit 1
fi

export DATABASE_URL="postgresql://${POSTGRES_USER}:${POSTGRES_PASSWORD}@127.0.0.1:${POSTGRES_PORT}/${POSTGRES_DB}"
export REDIS_URL="redis://127.0.0.1:${REDIS_PORT}/0"
export PGHOST=127.0.0.1
export PGPORT="$POSTGRES_PORT"
export PGUSER="$POSTGRES_USER"
export PGDATABASE="$POSTGRES_DB"
export REDIS_HOST=127.0.0.1
export REDIS_DB=0
export PORT RUST_LOG
unset POSTGRES_PASSWORD POSTGRES_SUPERUSER_PASSWORD ADMIN_PASSWORD PGPASSWORD

gosu lauwk /usr/local/bin/lauwk &
APP_PID=$!

set +e
wait -n "$PG_PID" "$REDIS_PID" "$APP_PID"
STATUS=$?
set -e
shutdown "$STATUS"
