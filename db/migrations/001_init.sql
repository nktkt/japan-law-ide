-- Japan Law IDE Viewer — PostgreSQL 17 + PGroonga Initial Schema
-- Auto-executed on first container init via /docker-entrypoint-initdb.d/001_init.sql
-- Safe to re-run (idempotent DDL).

CREATE EXTENSION IF NOT EXISTS pgroonga;

-- ---------------------------------------------------------------------------
-- 1. Metadata & Index Watermarks
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS index_meta (
    key        TEXT PRIMARY KEY,
    value      TEXT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- ---------------------------------------------------------------------------
-- 2. Laws Catalog
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS laws (
    law_path              TEXT PRIMARY KEY,
    kind                  TEXT NOT NULL,
    kind_label            TEXT NOT NULL,
    year                  INT NOT NULL DEFAULT 0,
    number                TEXT NOT NULL DEFAULT '',
    law_num               TEXT NOT NULL DEFAULT '',
    title                 TEXT NOT NULL,
    law_id                TEXT NOT NULL DEFAULT '',
    has_mishiko           BOOLEAN NOT NULL DEFAULT FALSE,
    mishiko_article_count INT NOT NULL DEFAULT 0,
    revision_count        INT NOT NULL DEFAULT 0,
    latest_in_force       TEXT
);

CREATE INDEX IF NOT EXISTS idx_laws_kind
    ON laws (kind);

CREATE INDEX IF NOT EXISTS idx_laws_has_mishiko
    ON laws (has_mishiko) WHERE has_mishiko = TRUE;

CREATE INDEX IF NOT EXISTS idx_laws_pgroonga
    ON laws USING pgroonga (title, law_num);

-- ---------------------------------------------------------------------------
-- 3. Articles (Full Statutory Text + PGroonga CJK Search)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS articles (
    id           BIGSERIAL PRIMARY KEY,
    law_path     TEXT NOT NULL,
    file         TEXT NOT NULL,
    section_type TEXT NOT NULL DEFAULT 'main',
    article_num  TEXT NOT NULL DEFAULT '',
    article_key  TEXT NOT NULL DEFAULT '',
    caption      TEXT NOT NULL DEFAULT '',
    chapter      TEXT NOT NULL DEFAULT '',
    body_text    TEXT NOT NULL,
    has_mishiko  BOOLEAN NOT NULL DEFAULT FALSE,
    UNIQUE (law_path, file)
);

CREATE INDEX IF NOT EXISTS idx_articles_law_path
    ON articles (law_path);

CREATE INDEX IF NOT EXISTS idx_articles_pgroonga
    ON articles USING pgroonga (caption, article_num, body_text);

-- ---------------------------------------------------------------------------
-- 4. Judicial Decisions (裁判例 + PGroonga CJK Search)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS cases (
    case_id           TEXT PRIMARY KEY,
    path              TEXT NOT NULL UNIQUE,
    court             TEXT NOT NULL,
    court_group       TEXT NOT NULL,
    court_group_label TEXT NOT NULL,
    year              INT NOT NULL DEFAULT 0,
    month             INT NOT NULL DEFAULT 0,
    decision_date     TEXT NOT NULL DEFAULT '',
    case_no           TEXT NOT NULL DEFAULT '',
    case_name         TEXT NOT NULL DEFAULT '',
    case_type         TEXT NOT NULL DEFAULT '',
    decision_type     TEXT NOT NULL DEFAULT '',
    summary           TEXT NOT NULL DEFAULT '',
    body_text         TEXT NOT NULL DEFAULT '',
    source_url        TEXT,
    commit_sha        TEXT,
    cited_laws        TEXT[] NOT NULL DEFAULT '{}',
    cited_law_titles  TEXT[] NOT NULL DEFAULT '{}',
    cited_count       INT NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_cases_court_group_date
    ON cases (court_group, decision_date DESC);

CREATE INDEX IF NOT EXISTS idx_cases_court_date
    ON cases (court, decision_date DESC);

CREATE INDEX IF NOT EXISTS idx_cases_case_type
    ON cases (case_type);

CREATE INDEX IF NOT EXISTS idx_cases_year
    ON cases (year);

CREATE INDEX IF NOT EXISTS idx_cases_decision_date
    ON cases (decision_date DESC);

CREATE INDEX IF NOT EXISTS idx_cases_cited_laws_gin
    ON cases USING GIN (cited_laws);

CREATE INDEX IF NOT EXISTS idx_cases_pgroonga
    ON cases USING pgroonga (case_name, case_no, court, summary, body_text);

-- ---------------------------------------------------------------------------
-- 5. Case -> Statute Citations (裁判例 → 条文 逆引き)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS case_citations (
    id            BIGSERIAL PRIMARY KEY,
    case_id       TEXT NOT NULL,
    law_path      TEXT NOT NULL,
    file          TEXT NOT NULL,
    article_num   TEXT NOT NULL DEFAULT '',
    citation_text TEXT NOT NULL DEFAULT '',
    occurrences   INT NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_case_citations_law_file
    ON case_citations (law_path, file);

CREATE INDEX IF NOT EXISTS idx_case_citations_law
    ON case_citations (law_path);

CREATE INDEX IF NOT EXISTS idx_case_citations_case_id
    ON case_citations (case_id);

-- ---------------------------------------------------------------------------
-- 6. Cross-Law Statute References (法令間参照・準用グラフ)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS statute_refs (
    id                 BIGSERIAL PRIMARY KEY,
    source_law         TEXT NOT NULL,
    source_law_title   TEXT NOT NULL,
    source_kind_label  TEXT NOT NULL DEFAULT '',
    source_file        TEXT NOT NULL,
    source_article_num TEXT NOT NULL DEFAULT '',
    source_caption     TEXT NOT NULL DEFAULT '',
    source_line_no     INT NOT NULL DEFAULT 1,
    target_law         TEXT NOT NULL,
    target_file        TEXT NOT NULL,
    target_article_num TEXT NOT NULL DEFAULT '',
    ref_text           TEXT NOT NULL DEFAULT '',
    snippet            TEXT NOT NULL DEFAULT '',
    is_junyo           BOOLEAN NOT NULL DEFAULT FALSE
);

CREATE INDEX IF NOT EXISTS idx_statute_refs_target_article
    ON statute_refs (target_law, target_file);

CREATE INDEX IF NOT EXISTS idx_statute_refs_target_law
    ON statute_refs (target_law);

CREATE INDEX IF NOT EXISTS idx_statute_refs_source_article
    ON statute_refs (source_law, source_file);

-- ---------------------------------------------------------------------------
-- 7. Legal Linter & Statutory Vulnerability Diagnostics (問題パネル)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS diagnostics (
    id                TEXT PRIMARY KEY,
    law_path          TEXT NOT NULL,
    law_title         TEXT NOT NULL DEFAULT '',
    kind_label        TEXT NOT NULL DEFAULT '',
    file              TEXT,
    article_num       TEXT,
    severity          TEXT NOT NULL,
    category          TEXT NOT NULL,
    category_label    TEXT NOT NULL,
    message           TEXT NOT NULL,
    line_no           INT,
    snippet           TEXT,
    reviewed          BOOLEAN NOT NULL DEFAULT FALSE,
    review_verdict    TEXT,
    review_note       TEXT,
    is_drafting_error BOOLEAN NOT NULL DEFAULT FALSE
);

CREATE INDEX IF NOT EXISTS idx_diagnostics_law_file
    ON diagnostics (law_path, file);

CREATE INDEX IF NOT EXISTS idx_diagnostics_category
    ON diagnostics (category);

CREATE INDEX IF NOT EXISTS idx_diagnostics_reviewed
    ON diagnostics (reviewed);

CREATE INDEX IF NOT EXISTS idx_diagnostics_severity
    ON diagnostics (severity);

CREATE INDEX IF NOT EXISTS idx_diagnostics_drafting
    ON diagnostics (is_drafting_error);

CREATE INDEX IF NOT EXISTS idx_diagnostics_pgroonga
    ON diagnostics USING pgroonga (law_title, message, snippet);

-- ---------------------------------------------------------------------------
-- 8. Workspace Research Projects & Annotations (リサーチノート — 永続ユーザーデータ)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS workspace_projects (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    color       TEXT NOT NULL DEFAULT 'sky',
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

INSERT INTO workspace_projects (id, name, description, color, created_at, updated_at)
VALUES (
    'default',
    '一般リサーチ',
    'デフォルトの調査・学習メモ',
    'sky',
    to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
    to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"')
)
ON CONFLICT (id) DO NOTHING;

CREATE TABLE IF NOT EXISTS workspace_annotations (
    id           TEXT PRIMARY KEY,
    project_id   TEXT NOT NULL REFERENCES workspace_projects(id) ON DELETE CASCADE,
    target_kind  TEXT NOT NULL,
    law_path     TEXT,
    file         TEXT,
    case_id      TEXT,
    target_title TEXT NOT NULL DEFAULT '',
    line_no      INT NOT NULL DEFAULT 1,
    para_num     INT,
    quote_text   TEXT NOT NULL DEFAULT '',
    memo         TEXT NOT NULL DEFAULT '',
    color        TEXT NOT NULL DEFAULT 'amber',
    tags         TEXT[] NOT NULL DEFAULT '{}',
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_workspace_annotations_project
    ON workspace_annotations (project_id);

CREATE INDEX IF NOT EXISTS idx_workspace_annotations_target_article
    ON workspace_annotations (target_kind, law_path, file);

CREATE INDEX IF NOT EXISTS idx_workspace_annotations_case_id
    ON workspace_annotations (case_id);

-- ---------------------------------------------------------------------------
-- 9. Comparative Global Law API Cache (JSONB)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS global_law_cache (
    cache_key  TEXT PRIMARY KEY,
    endpoint   TEXT NOT NULL,
    payload    JSONB NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_global_law_cache_expires
    ON global_law_cache (expires_at);
