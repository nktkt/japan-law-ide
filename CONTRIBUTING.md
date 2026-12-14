# Contributing to Japan Law IDE Viewer

Contributions, bug reports, legal parsing edge cases, and UX improvements are welcome!

## Prerequisites

- **Docker** (PostgreSQL 17 + PGroonga container via `docker compose`)
- **Rust** (`>= 1.94`, edition 2021)
- **Node.js / npm** (for the React 19 + TypeScript + Vite frontend)
- Cloned statute & caselaw corpora:

```bash
git clone https://github.com/lexifina/japan-law.git data/japan-law
git clone https://github.com/lexifina/japan-law-caselaw.git data/japan-law-caselaw
```

## Development Workflow

```bash
# Start Docker Postgres, Rust server (:8000), and Vite HMR (:5173)
./start.sh --dev
```

## Running Checks & Tests

```bash
# 1. Frontend typecheck & production build
cd frontend
npm ci
npx tsc --noEmit
npm run build

# 2. Rust lint & unit tests (no database required)
cd ../backend-rs
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --lib

# 3. Full Rust integration test suite (requires a dedicated `*_test` database)
LAWIDE_TEST_DATABASE_URL="postgres://lawide:lawide@127.0.0.1:5433/lawide_test" \
  cargo test --workspace -- --test-threads=1
```

> **Note**: Integration tests refuse to run against non-test databases (such as `lawide`) so local research data and user accounts are protected from accidental truncation.

## Pull Request Checklist

- [ ] No real API keys, `.lawide-master.key`, `.env`, or personal absolute paths committed
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes with zero warnings
- [ ] `cargo test --workspace --lib` passes (and integration tests pass when touching DB/auth/API routes)
- [ ] `npx tsc --noEmit && npm run build` succeeds with zero errors
- [ ] Documentation / `README.md` updated for new environment variables or user-facing features
