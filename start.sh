#!/usr/bin/env bash
set -euo pipefail

export PATH="/usr/local/bin:/opt/homebrew/bin:${HOME}/.cargo/bin:${HOME}/.bun/bin:${PATH}"

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BACKEND_RS_DIR="${ROOT_DIR}/backend-rs"
FRONTEND_DIR="${ROOT_DIR}/frontend"
REPO_DIR="${JAPAN_LAW_REPO_DIR:-${ROOT_DIR}/data/japan-law}"
CASELAW_REPO_DIR="${JAPAN_LAW_CASELAW_REPO_DIR:-${ROOT_DIR}/data/japan-law-caselaw}"
SQLITE_CACHE_DIR="${SQLITE_CACHE_DIR:-${JAPAN_LAW_CACHE_DIR:-${ROOT_DIR}/backend/cache}}"

HOST="${HOST:-127.0.0.1}"
PORT="${PORT:-8000}"
POSTGRES_PORT="${POSTGRES_PORT:-5433}"
POSTGRES_USER="${POSTGRES_USER:-lawide}"
POSTGRES_PASSWORD="${POSTGRES_PASSWORD:-lawide}"
POSTGRES_DB="${POSTGRES_DB:-lawide}"
DATABASE_URL="${DATABASE_URL:-postgres://${POSTGRES_USER}:${POSTGRES_PASSWORD}@127.0.0.1:${POSTGRES_PORT}/${POSTGRES_DB}}"
GLOSSARY_JSON_PATH="${GLOSSARY_JSON_PATH:-${BACKEND_RS_DIR}/data/legal_glossary_en.json}"

SERVER_BIN="${BACKEND_RS_DIR}/target/release/lawide-server"
INGEST_BIN="${BACKEND_RS_DIR}/target/release/lawide-ingest"

export HOST PORT POSTGRES_PORT POSTGRES_USER POSTGRES_PASSWORD POSTGRES_DB DATABASE_URL
export JAPAN_LAW_REPO_DIR="${REPO_DIR}"
export JAPAN_LAW_CASELAW_REPO_DIR="${CASELAW_REPO_DIR}"
export FRONTEND_DIST_DIR="${FRONTEND_DIR}/dist"
export GLOSSARY_JSON_PATH
export SQLITE_CACHE_DIR

usage() {
  cat <<'EOF'
法令・判例 IDE ビューア (Japan Law IDE Viewer) 起動スクリプト
Rust (Axum + sqlx) + Docker PostgreSQL 17 (PGroonga)

使い方:
  ./start.sh                    Docker PostgreSQL 自動起動 + Rust リリースサーバー起動 (既定ポート: 8000)
  ./start.sh --dev              開発モード起動 (Docker Postgres + Rust サーバー :8000 + Vite HMR :5173)
  ./start.sh --sync [--force]   data/japan-law (main & mishiko) および data/japan-law-caselaw (main) を
                                最新に同期し、Rust ネイティブインジェスタ (lawide-ingest --from-repos) で
                                PostgreSQL (PGroonga) インデックスを更新 (リサーチノートは保持)
  ./start.sh --ingest-sqlite [--force]
                                既存 backend/cache/*.db から PostgreSQL へ高速 COPY 移行
  ./start.sh --help             このヘルプを表示

環境変数:
  HOST                        待受ホスト (既定: 127.0.0.1)
  PORT                        バックエンドの待受ポート (既定: 8000)
  POSTGRES_PORT               Docker PostgreSQL ホストポート (既定: 5433)
  DATABASE_URL                PostgreSQL 接続 URL (既定: postgres://lawide:lawide@127.0.0.1:5433/lawide)
  JAPAN_LAW_REPO_DIR          法令リポジトリのパス (既定: data/japan-law)
  JAPAN_LAW_CASELAW_REPO_DIR  判例リポジトリのパス (既定: data/japan-law-caselaw)
  RUST_LOG                    ログレベル (例: lawide_server=info,tower_http=info)
  LAWIDE_ALLOWED_HOSTS        追加で受け付ける Host 名 (カンマ区切り。IP 直指定・localhost は常に許可)
  LAWIDE_ALLOWED_ORIGINS      状態変更リクエストを許可する追加オリジン (カンマ区切り)
  LAWIDE_ALLOW_REMOTE_SETUP   1 でループバック以外からの初回セットアップキー発行を許可
  LAWIDE_GIT_TIMEOUT_SECS     git サブプロセスの実行時間上限・秒 (既定: 120、0 で無制限)
EOF
}

ensure_postgres() {
  if ! command -v docker >/dev/null 2>&1; then
    echo "エラー: docker コマンドが見つかりません。Docker Desktop 等をインストール・起動してください。" >&2
    exit 1
  fi
  if ! docker info >/dev/null 2>&1; then
    echo "エラー: Docker デーモンに接続できません。Docker Desktop を起動してから再実行してください。" >&2
    exit 1
  fi

  echo "[postgres] Docker PostgreSQL 17 + PGroonga (127.0.0.1:${POSTGRES_PORT}) を確認・起動しています..."
  (cd "${ROOT_DIR}" && docker compose up -d postgres)

  local i health
  for i in $(seq 1 60); do
    health="$(docker inspect -f '{{if .State.Health}}{{.State.Health.Status}}{{else}}{{.State.Status}}{{end}}' lawide-postgres 2>/dev/null || echo "starting")"
    if [[ "${health}" == "healthy" ]]; then
      echo "[postgres] healthy (127.0.0.1:${POSTGRES_PORT}/${POSTGRES_DB})"
      if [[ -f "${ROOT_DIR}/db/migrations/002_auth_ux_projects.sql" ]]; then
        local has_users
        has_users="$(docker exec lawide-postgres psql -U "${POSTGRES_USER}" -d "${POSTGRES_DB}" -tAc "SELECT to_regclass('public.users') IS NOT NULL;" 2>/dev/null | tr -d '[:space:]' || echo "f")"
        if [[ "${has_users}" != "t" ]]; then
          echo "[postgres] Wave 5 マイグレーション (002_auth_ux_projects.sql) を適用しています..."
          docker exec -i lawide-postgres psql -U "${POSTGRES_USER}" -d "${POSTGRES_DB}" -v ON_ERROR_STOP=1 < "${ROOT_DIR}/db/migrations/002_auth_ux_projects.sql" >/dev/null
        fi
      fi
      if [[ -f "${ROOT_DIR}/db/migrations/003_security_hardening.sql" ]]; then
        local has_totp_step
        has_totp_step="$(docker exec lawide-postgres psql -U "${POSTGRES_USER}" -d "${POSTGRES_DB}" -tAc "SELECT EXISTS(SELECT 1 FROM information_schema.columns WHERE table_schema='public' AND table_name='users' AND column_name='totp_last_used_step');" 2>/dev/null | tr -d '[:space:]' || echo "f")"
        if [[ "${has_totp_step}" != "t" ]]; then
          echo "[postgres] セキュリティ強化マイグレーション (003_security_hardening.sql) を適用しています..."
          docker exec -i lawide-postgres psql -U "${POSTGRES_USER}" -d "${POSTGRES_DB}" -v ON_ERROR_STOP=1 < "${ROOT_DIR}/db/migrations/003_security_hardening.sql" >/dev/null
        fi
      fi
      return 0
    fi
    sleep 1
  done

  echo "エラー: Docker PostgreSQL (lawide-postgres) がタイムアウト内に healthy になりませんでした (現在: ${health:-unknown})。" >&2
  docker logs --tail 30 lawide-postgres >&2 || true
  exit 1
}

ensure_rust_binaries() {
  if [[ -x "${SERVER_BIN}" && -x "${INGEST_BIN}" ]]; then
    return 0
  fi

  if ! command -v cargo >/dev/null 2>&1; then
    echo "エラー: cargo が見つかりません。Rust ツールチェインをインストールしてください。" >&2
    exit 1
  fi

  echo "[rust] リリースバイナリが見つからないためビルドします (cargo build --release --workspace)..."
  if [[ -n "${SSL_CERT_FILE:-}" && -z "${CARGO_HTTP_CAINFO:-}" ]]; then
    export CARGO_HTTP_CAINFO="${SSL_CERT_FILE}"
  fi
  (cd "${BACKEND_RS_DIR}" && cargo build --release --workspace)
}

ensure_db_populated() {
  local laws_count
  laws_count="$(docker exec lawide-postgres psql -U "${POSTGRES_USER}" -d "${POSTGRES_DB}" -tAc "SELECT COUNT(*) FROM laws;" 2>/dev/null | tr -d '[:space:]' || echo "0")"
  if [[ "${laws_count}" =~ ^[0-9]+$ ]] && (( laws_count > 0 )); then
    return 0
  fi

  echo "[ingest] PostgreSQL が空のため初回インデックス投入を実行します..."
  if [[ -f "${SQLITE_CACHE_DIR}/index.db" ]]; then
    echo "[ingest] 既存の SQLite キャッシュ (${SQLITE_CACHE_DIR}) から高速 COPY 移行します..."
    "${INGEST_BIN}" --from-sqlite --database-url "${DATABASE_URL}"
  else
    echo "[ingest] Git リポジトリから Rust ネイティブ並列投入を実行します..."
    "${INGEST_BIN}" --from-repos --database-url "${DATABASE_URL}"
  fi
}

ensure_frontend_deps() {
  if [[ ! -d "${FRONTEND_DIR}/node_modules" ]]; then
    echo "[frontend] node_modules が見つからないため npm install を実行します..."
    (cd "${FRONTEND_DIR}" && npm install)
  fi
}

ensure_frontend_dist() {
  if [[ ! -f "${FRONTEND_DIR}/dist/index.html" ]]; then
    echo "[frontend] frontend/dist が見つからないためビルドを実行します..."
    ensure_frontend_deps
    (cd "${FRONTEND_DIR}" && npm run build)
  fi
}

check_repo() {
  if [[ ! -d "${REPO_DIR}/.git" ]]; then
    echo "エラー: 法令リポジトリが見つかりません: ${REPO_DIR}" >&2
    echo "以下でフル履歴クローンを実行してください:" >&2
    echo "  git clone https://github.com/lexifina/japan-law.git \"${REPO_DIR}\"" >&2
    exit 1
  fi
}

check_caselaw_repo_notice() {
  if [[ ! -d "${CASELAW_REPO_DIR}/.git" ]]; then
    echo "[info] 判例リポジトリが見つかりません (法令機能のみで起動します): ${CASELAW_REPO_DIR}"
    echo "[info] 判例機能を有効にするには以下でクローンしてください:"
    echo "  git clone https://github.com/lexifina/japan-law-caselaw.git \"${CASELAW_REPO_DIR}\""
  fi
}

run_prod() {
  check_repo
  check_caselaw_repo_notice
  ensure_postgres
  ensure_rust_binaries
  ensure_db_populated
  ensure_frontend_dist

  echo ""
  echo "============================================================"
  echo "  法令・判例 IDE ビューア (Japan Law IDE Viewer — Rust + PGroonga)"
  echo "  URL        : http://localhost:${PORT}/  (YubiKey/WebAuthn 推奨)"
  echo "               http://${HOST}:${PORT}/"
  echo "  PostgreSQL : 127.0.0.1:${POSTGRES_PORT}/${POSTGRES_DB}"
  echo "============================================================"
  echo ""
  exec "${SERVER_BIN}"
}

run_dev() {
  check_repo
  check_caselaw_repo_notice
  ensure_postgres
  ensure_rust_binaries
  ensure_db_populated
  ensure_frontend_deps

  if [[ "${PORT}" != "8000" ]]; then
    echo "[注意] frontend/vite.config.ts の /api プロキシ先は http://127.0.0.1:8000 です (現在の PORT=${PORT})。"
  fi

  local backend_pid=""
  local frontend_pid=""

  cleanup() {
    trap - INT TERM EXIT
    echo ""
    echo "[dev] サーバーを停止しています..."
    if [[ -n "${frontend_pid}" ]] && kill -0 "${frontend_pid}" 2>/dev/null; then
      kill -TERM "${frontend_pid}" 2>/dev/null || true
    fi
    if [[ -n "${backend_pid}" ]] && kill -0 "${backend_pid}" 2>/dev/null; then
      kill -TERM "${backend_pid}" 2>/dev/null || true
    fi
    wait "${frontend_pid}" 2>/dev/null || true
    wait "${backend_pid}" 2>/dev/null || true
  }
  trap cleanup INT TERM EXIT

  echo ""
  echo "============================================================"
  echo "  法令・判例 IDE ビューア (開発モード — Rust + PGroonga)"
  echo "  Frontend (Vite HMR) : http://localhost:5173/"
  echo "  Backend  (Axum/Rust): http://${HOST}:${PORT}/"
  echo "  PostgreSQL (Docker) : 127.0.0.1:${POSTGRES_PORT}/${POSTGRES_DB}"
  echo "  Ctrl+C で両方まとめて停止します"
  echo "============================================================"
  echo ""

  (
    exec "${SERVER_BIN}"
  ) &
  backend_pid=$!

  (
    cd "${FRONTEND_DIR}"
    exec npm run dev
  ) &
  frontend_pid=$!

  while true; do
    if ! kill -0 "${backend_pid}" 2>/dev/null; then
      wait "${backend_pid}" || true
      break
    fi
    if ! kill -0 "${frontend_pid}" 2>/dev/null; then
      wait "${frontend_pid}" || true
      break
    fi
    sleep 1
  done
}

run_sync() {
  local force_flag=""
  if [[ "${1:-}" == "--force" || "${1:-}" == "-f" ]]; then
    force_flag="--force"
  fi

  check_repo
  echo "[sync] origin から最新の法令履歴 (japan-law) を取得します..."
  git -C "${REPO_DIR}" fetch origin

  echo "[sync] japan-law の main ブランチを fast-forward 更新します..."
  git -C "${REPO_DIR}" checkout -q main
  git -C "${REPO_DIR}" merge --ff-only origin/main

  echo "[sync] japan-law の mishiko ブランチを fast-forward 更新します..."
  if git -C "${REPO_DIR}" show-ref --verify --quiet refs/heads/mishiko; then
    git -C "${REPO_DIR}" fetch origin mishiko:mishiko
  else
    git -C "${REPO_DIR}" branch --track mishiko origin/mishiko
  fi

  echo "[sync] japan-law の commit-graph (Bloom filter) を更新します..."
  git -C "${REPO_DIR}" commit-graph write --reachable --changed-paths

  local main_sha mishiko_sha caselaw_sha="(未取得)"
  main_sha="$(git -C "${REPO_DIR}" rev-parse --short main)"
  mishiko_sha="$(git -C "${REPO_DIR}" rev-parse --short mishiko)"

  if [[ -d "${CASELAW_REPO_DIR}/.git" ]]; then
    echo "[sync] origin から最新の判例履歴 (japan-law-caselaw) を取得します..."
    git -C "${CASELAW_REPO_DIR}" fetch origin

    echo "[sync] japan-law-caselaw の main ブランチを fast-forward 更新します..."
    git -C "${CASELAW_REPO_DIR}" checkout -q main
    git -C "${CASELAW_REPO_DIR}" merge --ff-only origin/main

    echo "[sync] japan-law-caselaw の commit-graph (Bloom filter) を更新します..."
    git -C "${CASELAW_REPO_DIR}" commit-graph write --reachable --changed-paths

    caselaw_sha="$(git -C "${CASELAW_REPO_DIR}" rev-parse --short main)"
  else
    echo "[sync] 判例リポジトリ (${CASELAW_REPO_DIR}) が未取得のためスキップしました。"
    echo "       導入するには以下を実行してください:"
    echo "         git clone https://github.com/lexifina/japan-law-caselaw.git \"${CASELAW_REPO_DIR}\""
  fi

  ensure_postgres
  ensure_rust_binaries

  echo "[sync] Rust ネイティブ並列インジェスタ (lawide-ingest --from-repos) で PostgreSQL (PGroonga) を更新します..."
  echo "[sync] ※ ユーザーのリサーチノート (workspace_projects / workspace_annotations) は安全に保持されます。"
  if [[ -n "${force_flag}" ]]; then
    "${INGEST_BIN}" --from-repos --force --database-url "${DATABASE_URL}"
  else
    "${INGEST_BIN}" --from-repos --database-url "${DATABASE_URL}"
  fi

  echo ""
  echo "[sync] 完了しました:"
  echo "  japan-law main         : ${main_sha}"
  echo "  japan-law mishiko      : ${mishiko_sha}"
  echo "  japan-law-caselaw main : ${caselaw_sha}"
  echo "  PostgreSQL (PGroonga)  : 127.0.0.1:${POSTGRES_PORT}/${POSTGRES_DB}"
}

run_ingest_sqlite() {
  local force_flag=""
  if [[ "${1:-}" == "--force" || "${1:-}" == "-f" ]]; then
    force_flag="--force"
  fi
  check_repo
  ensure_postgres
  ensure_rust_binaries
  if [[ -n "${force_flag}" ]]; then
    "${INGEST_BIN}" --from-sqlite --force --database-url "${DATABASE_URL}"
  else
    "${INGEST_BIN}" --from-sqlite --database-url "${DATABASE_URL}"
  fi
}

case "${1:-}" in
  "")
    run_prod
    ;;
  --dev)
    run_dev
    ;;
  --sync)
    run_sync "${2:-}"
    ;;
  --ingest-sqlite)
    run_ingest_sqlite "${2:-}"
    ;;
  -h|--help)
    usage
    ;;
  *)
    echo "不明なオプション: $1" >&2
    usage >&2
    exit 2
    ;;
esac
