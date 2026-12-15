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
PASSWORD_FILE="${DATA_DIR}/.postgres_password"

for name in "$POSTGRES_USER" "$POSTGRES_DB"; do
  if [[ ! "$name" =~ ^[a-zA-Z_][a-zA-Z0-9_]{0,62}$ ]]; then
    echo "Invalid PostgreSQL identifier: $name" >&2
    exit 1
  fi
done

mkdir -p "$DATA_DIR" "$PGDATA" "$REDIS_DIR" /run/postgresql
chown root:root "$DATA_DIR"
chmod 0755 "$DATA_DIR"
chown -R postgres:postgres "$PGDATA"
chown -R redis:redis "$REDIS_DIR"
chmod 0700 "$PGDATA" "$REDIS_DIR"
chown postgres:postgres /run/postgresql
chmod 2770 /run/postgresql

if [[ ! -s "$PGDATA/PG_VERSION" ]]; then
  if [[ -z "${POSTGRES_PASSWORD:-}" ]]; then
    if [[ -s "$PASSWORD_FILE" ]]; then
      POSTGRES_PASSWORD="$(cat "$PASSWORD_FILE")"
    else
      POSTGRES_PASSWORD="$(od -An -N32 -tx1 /dev/urandom | tr -d ' \n')"
    fi
  fi

  if [[ ! "$POSTGRES_PASSWORD" =~ ^[a-zA-Z0-9._~-]{16,128}$ ]]; then
    echo "POSTGRES_PASSWORD must be 16-128 URL-safe characters (letters, digits, . _ ~ -)." >&2
    exit 1
  fi

  printf '%s' "$POSTGRES_PASSWORD" > "$PASSWORD_FILE"
  chmod 0600 "$PASSWORD_FILE"

  install -o postgres -g postgres -m 0600 /dev/null /run/lauwk-pg-password
  printf '%s\n' "$POSTGRES_PASSWORD" > /run/lauwk-pg-password
  gosu postgres initdb -D "$PGDATA" --username="$POSTGRES_USER" \
    --pwfile=/run/lauwk-pg-password --auth-local=scram-sha-256 --auth-host=scram-sha-256
  rm -f /run/lauwk-pg-password
else
  if [[ -s "$PASSWORD_FILE" ]]; then
    STORED_PASSWORD="$(cat "$PASSWORD_FILE")"
    if [[ -n "${POSTGRES_PASSWORD:-}" && "$POSTGRES_PASSWORD" != "$STORED_PASSWORD" ]]; then
      echo "POSTGRES_PASSWORD differs from the password used by the existing data volume." >&2
      echo "Keep the original value or rotate the PostgreSQL role password manually." >&2
      exit 1
    fi
    POSTGRES_PASSWORD="$STORED_PASSWORD"
  elif [[ -z "${POSTGRES_PASSWORD:-}" ]]; then
    echo "Existing PostgreSQL data has no password file. Set POSTGRES_PASSWORD explicitly." >&2
    exit 1
  fi
fi

if [[ ! "$POSTGRES_PASSWORD" =~ ^[a-zA-Z0-9._~-]{16,128}$ ]]; then
  echo "POSTGRES_PASSWORD must be 16-128 URL-safe characters." >&2
  exit 1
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
  if pg_isready -h 127.0.0.1 -p "$POSTGRES_PORT" -U "$POSTGRES_USER" -d postgres >/dev/null 2>&1; then
    break
  fi
  if ! kill -0 "$PG_PID" 2>/dev/null; then
    echo "PostgreSQL exited during startup." >&2
    wait "$PG_PID" || true
    exit 1
  fi
  sleep 1
done
if ! pg_isready -h 127.0.0.1 -p "$POSTGRES_PORT" -U "$POSTGRES_USER" -d postgres >/dev/null 2>&1; then
  echo "PostgreSQL did not become ready in time." >&2
  exit 1
fi

export PGPASSWORD="$POSTGRES_PASSWORD"
if ! gosu postgres psql -h 127.0.0.1 -p "$POSTGRES_PORT" -U "$POSTGRES_USER" \
  -d postgres -tAc "SELECT 1 FROM pg_database WHERE datname = '$POSTGRES_DB'" | grep -q 1; then
  gosu postgres createdb -h 127.0.0.1 -p "$POSTGRES_PORT" \
    -U "$POSTGRES_USER" --owner="$POSTGRES_USER" "$POSTGRES_DB"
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

gosu lauwk /usr/local/bin/lauwk &
APP_PID=$!

set +e
wait -n "$PG_PID" "$REDIS_PID" "$APP_PID"
STATUS=$?
set -e
shutdown "$STATUS"
