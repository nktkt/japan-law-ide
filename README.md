<div align="center">

<img src="assets/lawide-icon.png" alt="Japan Law IDE Logo" width="128" />

# 法令・判例 IDE ビューア (Japan Law IDE Viewer)

**日本の現行法令 8,999 件・未施行改正 707 法令・裁判例 59,447 件を、コードリーディング感覚で横断探索・精読・分析するローカル IDE**

![Rust](https://img.shields.io/badge/Rust-Axum%200.8%20%2B%20sqlx-DEA584?style=flat-square&logo=rust&logoColor=white)
![PostgreSQL](https://img.shields.io/badge/PostgreSQL%2017-PGroonga%204-336791?style=flat-square&logo=postgresql&logoColor=white)
![React](https://img.shields.io/badge/React%2019-TypeScript%20%2B%20Tailwind%20v4-61DAFB?style=flat-square&logo=react&logoColor=black)
![Auth](https://img.shields.io/badge/Auth-Argon2id%20%C2%B7%20TOTP%202FA%20%C2%B7%20YubiKey%20FIDO2-2E7D32?style=flat-square)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg?style=flat-square)](LICENSE)

</div>

---

![メイン IDE 画面 — 法令条文リーディング・Inline Git Blame・括弧ハイライト・定義語インスペクタ](docs/screenshots/01-main-ide.png)

日本の現行法令（8,999件・435,117条文）・公布済み未施行改正（`mishiko` ブランチ・707法令・9,548条文）を収録した [`lexifina/japan-law`](https://github.com/lexifina/japan-law) と、最高裁・知財高裁・高裁・地裁・簡裁の裁判例（77 裁判所・59,447 件、1947〜2026 年）を収録した [`lexifina/japan-law-caselaw`](https://github.com/lexifina/japan-law-caselaw) を、ソースコードリーディング用の IDE 感覚で横断探索・精読・分析できるローカル Web アプリケーションです。

バックエンドは **Rust（Axum 0.8 + sqlx + Rayon）** と **Docker PostgreSQL 17 + PGroonga 4** で構成されており、約 119 万行の法令・判例・法令間参照・診断データをネイティブ CJK 全文検索と低レイテンシ API で高速処理します。

## 画面ギャラリー (Screenshots)

### 1. AI リーガル RAG（永続チャット履歴・じっくり思考・リアルタイム SSE 推論） & 読みやすさ設定・法律用語ガイド

| AI チャット履歴・じっくり思考・検索/推論トレース | 読みやすさ設定（配置・文字・送り仮名） & 法律用語ガイド |
| :---: | :---: |
| ![AI リーガル RAG — チャット履歴とリアルタイム検索・推論トレース](docs/screenshots/02-ai-deep-thinking-history.png) | ![読みやすさ・表示設定と法律用語ガイドのホバー解説](docs/screenshots/03-reader-ux-legal-terms.png) |

### 2. 参照関係コールグラフ（Call Graph） & 未施行改正（`mishiko`）

![参照関係コールグラフ・未施行改正・AI 構造解説](docs/screenshots/04-call-graph-and-ai.png)

### 3. 判例エクスプローラ（紙面ライトテーマ） & 比較法スプリットビュー

| 紙面ライトテーマ — 判例エクスプローラ & 最高裁大法廷判決 | 比較法スプリットビュー（日本法 著作権法30条の4 ⇄ 米国 17 U.S.C. § 107） |
| :---: | :---: |
| ![紙面ライトテーマ — 判例リーダーと参照条文](docs/screenshots/05-caselaw-light-theme.png) | ![比較法スプリットビュー — 著作権法 第30条の4 と米国フェアユース](docs/screenshots/06-comparative-global-law.png) |

### 4. 条文 × 判例 トレンド分析ダッシュボード

![条文 × 判例 トレンド分析ダッシュボード](docs/screenshots/07-analytics-dashboard.png)

### 5. 検索・操作履歴 & プロジェクト管理（ピン留め・複製・アーカイブ/復元）

| 検索・操作履歴（種別フィルタ・ワンクリック再実行） | リサーチプロジェクト管理（作成・名前変更・アーカイブ/復元・エクスポート） |
| :---: | :---: |
| ![検索・操作履歴パネル](docs/screenshots/08-activity-history.png) | ![リサーチプロジェクト管理モーダル](docs/screenshots/09-project-manager.png) |

### 6. 初回セットアップキー発行 & セキュリティ設定（2FA TOTP QR・YubiKey / パスキー）

| 初回セットアップ（ワンタイムセットアップキー発行・ログイン） | セキュリティ設定（Argon2id パスワード・TOTP 2FA QR・YubiKey / FIDO2） |
| :---: | :---: |
| ![初回セットアップキー発行画面](docs/screenshots/10-first-setup-auth.png) | ![アカウント・2段階認証 QR・YubiKey 設定モーダル](docs/screenshots/11-security-2fa-yubikey.png) |

## 主な機能

- **IDE 風ワークスペース**: マルチタブ（条文・判例混在対応）、分割エディタ（Split View で条文と判例・条文同士を並列閲覧）、リサイズ可能な左サイドバー・右インスペクタ、ブックマーク、戻る/進む履歴、ダーク IDE / ライト法令紙面テーマ切替。
- **静的解析による条文リーディング（Rust `lawide-parser`）**:
  - **他条・他法令参照ジャンプ & ホバープレビュー**: `前条`・`前項`・`同条` などの相対参照、同一法令内参照、他法令参照（法令番号・法令名・略称エイリアス対応）を自動解決。ホバーで参照先条文を即座にプレビュー、クリックでジャンプ、`⌘/Ctrl+Click` で分割ペイン表示。
  - **定義語インライン解決**: 「この法律において『〇〇』とは〜」「以下『〇〇』という。」などの定義語・略称を自動抽出し、ホバー定義表示および定義元条文へのジャンプに対応。
  - **括弧書きハイライト / 減光 / 折りたたみ**: 入れ子の全角括弧 `（...）` を深さごとに解析し、標準・カラー・薄く（Dim）・折りたたみ（Collapse）の 4 モードで条文の骨格を読みやすく表示。
  - **準用・読替えマクロ展開**: `準用` 規定と `読替え` ルール・読替え表を自動展開し、置換前後をインライン差分で可視化。
  - **被参照検索 & 参照関係グラフ (Call Graph)**: 同一法令内および他法令（432,935 件の法令間参照インデックス）からの被参照、ならびに参照判例をノードグラフで可視化。
- **判例ビューア & 法令⇔判例 双方向クロスリンク & 時点同期 (Time-Travel Sync)**:
  - **判例エクスプローラ（左アクティビティバー `判例`）**: 59,447 件の裁判例を裁判所グループ（最高裁 / 知財高裁 / 高裁 / 地裁 / 簡裁）・事件分類（民事 / 刑事 / 行政 / 知財 / 労働 / その他）・裁判年・参照法令・キーワード・日付順で高速に絞り込み。
  - **条文 → 判例の逆引き（右インスペクタ `判例` タブ）**: 条文閲覧中に「この条文を直接参照する判例」および「この法令を参照する主要判例」を最高裁優先で即時表示。
  - **判例リーダー (`CaseViewer`) & 判決当時条文プレビュー**: 判決文中の参照条文（全角数字・漢数字・略称対応）をインライン抽出し、判決日時点の条文テキストおよび判決以降の改正有無を自動表示。
- **Git 履歴による法令タイムトラベル & Blame（Rust `lawide-git`）**:
  - **Inline Git Blame ガター**: 各行・各項を最後に改正した改正法令・施行日をインライン表示し、クリックでその改正の差分へ移動。
  - **時点参照 (Time-Travel) & 単語・文字レベル Diff**: 任意の日付・施行日時点の条文再現と、任意の 2 版間の Side-by-Side / Unified 差分比較。
- **施行予定 (`mishiko`) カレンダー & 規約・規程コンプライアンスチェック**:
  - 公布済み・未施行の法令改正（707 法令・9,548 条文）を月別・日別カレンダーで俯瞰し、社内規程・利用規約・プライバシーポリシー等のテキストから影響を受ける未施行改正・最近の改正を自動診断。
- **法令 Linter / 構造診断（問題パネル `⌘J`）**:
  - 17,940 件の静的脆弱性・誤記フラグ（レビュー済み 358 件・起案誤り 126 件）に加え、条文ごとの複雑度スコア・深い括弧ネスト・未解決参照・長文項をリアルタイム診断。
- **法令 × 判例 分析ダッシュボード**:
  - 年別判例推移、最多参照法令・条文ランキング、最多他法令被参照ランキング、最多改正法令、月別施行予定推移および条文別判例トレンドスパークラインを表示。
- **案件別プロジェクト管理・リサーチノート & ハイライトマーカー（永続 PostgreSQL 保存）**:
  - プロジェクトの作成・名前/説明/カラー変更・ピン留め・複製・アーカイブ/復元に対応。条文・判例の行単位にハイライト・メモ・タグを案件別で保存し、Markdown / JSON でエクスポート可能（`--sync` 実行時もユーザーデータは保持）。
- **AI 法令・判例 RAG アシスタント（`⌘I`）・永続チャット履歴・じっくり思考 SSE**:
  - API キー不要のローカル Grounded RAG 解説に加え、Ollama / OpenAI 互換 / Google Gemini / Anthropic Claude に接続可能（API キーは AES-256-GCM 暗号化して PostgreSQL に永続保存）。
  - 会話履歴セッション管理（ピン留め・アーカイブ・案件紐付け）、`高速` / `標準` / `じっくり思考` モード、および検索・推論プロセスをリアルタイム配信する SSE ストリーミングに対応。
- **認証・セキュリティ（初回セットアップキー・2FA TOTP・YubiKey / WebAuthn）**:
  - 初回起動時に 1 回限りのセットアップキー（`LAWIDE-...`）を発行してログインし、ユーザー名・パスワード（Argon2id）・TOTP 2 段階認証（QR コード＋バックアップコード 8 個）・YubiKey / パスキー（WebAuthn / FIDO2）を設定可能（`LAWIDE_DISABLE_AUTH=1` で無効化も可）。
- **検索・操作履歴 & リーディング UX**:
  - 全文検索・条文閲覧・判例閲覧・AI 質問を自動記録する操作履歴パネル。
  - 配置プリセット（標準 / 集中 Zen モード `⌘⇧Z` / リサーチ重視 / コンパクト）、Noto Sans JP・明朝体切替、文字サイズ・行間・最大幅調整、送り仮名・難読漢字ふりがな補助、120 語以上の法律用語ガイド（ホバー解説）、ショートカット一覧（`⌘/`）、印刷スタイルに対応。
- **日英対訳グロッサリー & 比較法スプリットビュー**:
  - 307 語の法令英訳用語集・主要条文対訳と、`global-law.lexifina.com` 連携（PostgreSQL JSONB キャッシュ付き）による日米欧・独仏韓台等の比較法並列閲覧。
- **超高速日本語全文検索（PostgreSQL 17 + PGroonga 4）**:
  - 法令名・条文本文・裁判例本文をスコープ切替（`すべて` / `法令` / `条文本文` / `判例`）で横断検索。PGroonga により 1〜2 文字の日本語クエリ（例: `有給`・`解雇`）や条番号検索（例: `9条` → `第九条`）にも `<mark>` ハイライト付きでミリ秒応答。

## アーキテクチャ & パフォーマンス

- **バックエンド**: Rust 7 クレートワークスペース（`backend-rs/`）— リリースバイナリ `lawide-server`（約 16 MB）＋ 並列バルクインジェスタ `lawide-ingest`（約 8 MB）。
- **データベース**: Docker PostgreSQL 17 + PGroonga 4（`groonga/pgroonga:latest-debian-17`、`arm64`/`amd64` 対応、永続ボリューム `lawide_pgdata`）。既定ホストポートは `127.0.0.1:5433`（ローカルの既存 PostgreSQL `:5432` との競合を回避、`POSTGRES_PORT` で変更可能）。
- **実測ベンチマーク（119 万行ロード済み Docker PostgreSQL / Apple Silicon）**:
  - 収録データ: 法令 `8,999` / 条文 `435,117` / 判例 `59,447` / 判例引用 `237,637` / 法令間参照 `432,935` / 診断フラグ `17,940`
  - PGroonga 横断検索 (`scope=all`): `有給` **~12 ms**、`解雇` **~18 ms**、`不法行為` **~34 ms**、`年次有給休暇` **~36 ms**、`9条` **~44 ms**
  - 他法令被参照 (`労働基準法 第39条`): **~3 ms** / 条文判例トレンド (`民法 第709条`): **~6 ms** / 条文別判例逆引き: **~23–28 ms**
  - 法令目次 (TOC): コールド **8 ms** / ウォーム **<0.1 ms**

## ディレクトリ構成

```text
japan-law-ide/
├── start.sh                        # ワンコマンド起動・開発・データ同期スクリプト (Docker Postgres + Rust)
├── docker-compose.yml              # PostgreSQL 17 + PGroonga コンテナ定義 (既定ポート 127.0.0.1:5433)
├── README.md                       # 本ドキュメント
├── assets/                         # アプリケーションアイコン素材
├── db/
│   └── migrations/
│       ├── 001_init.sql               # PostgreSQL 17 + PGroonga 初期スキーマ (法令・判例・参照・診断)
│       ├── 002_auth_ux_projects.sql   # 認証・2FA/WebAuthn・永続 AI・チャット履歴・操作履歴・表示設定・プロジェクト拡張
│       └── 003_security_hardening.sql # TOTP リプレイ防止・ワークスペース/注釈/AI チャット所有者スコープ用インデックス
├── backend-rs/                     # Rust バックエンド ワークスペース (Axum 0.8 + sqlx + Rayon)
│   ├── Cargo.toml
│   ├── data/
│   │   └── legal_glossary_en.json  # 日英法令用語集 (307 語)
│   └── crates/
│       ├── lawide-models/          # 共有 DTO・AppError・入力バリデータ
│       ├── lawide-parser/          # 日本語法令パーサ・準用展開・判例パーサ・Linter
│       ├── lawide-git/             # 法令カタログ・TOC・Git 履歴/Blame/時点参照・未施行エンジン
│       ├── lawide-db/              # PostgreSQL + PGroonga クエリ層・高速 COPY インジェスタ・履歴/設定/案件管理
│       ├── lawide-auth/            # 初回セットアップキー・Argon2id・セッション・TOTP 2FA・WebAuthn (YubiKey)
│       ├── lawide-ai/              # 暗号化永続 AI RAG・チャット履歴・Deep Thinking SSE・コンプライアンス診断・比較法
│       └── lawide-server/          # Axum HTTP サーバー & lawide-ingest CLI
├── frontend/                       # React 19 + TypeScript + Vite + Tailwind CSS v4 IDE UI
│   ├── src/
│   └── dist/                       # 本番ビルド成果物 (ビルド時に生成・gitignore 対象)
├── data/                           # 外部クローンデータ (gitignore 対象)
│   ├── japan-law/                  # lexifina/japan-law フル履歴クローン (main + mishiko)
│   └── japan-law-caselaw/          # lexifina/japan-law-caselaw フル履歴クローン (main, 59,447件)
└── docs/
    ├── REPO_NOTES.md               # japan-law リポジトリ構造・トレーラー・解析仕様メモ
    ├── CASELAW_NOTES.md            # japan-law-caselaw リポジトリ構造・77裁判所・トレーラー・引用解析仕様メモ
    └── screenshots/                # README 掲載用 UI スクリーンショット (11 枚)
```

## 起動方法

### 事前準備

- **Docker**（Docker Desktop 等が起動していること）
- **Rust**（バイナリ未ビルド時のみ `cargo` が必要）および **Node.js / npm**（`frontend/dist` 未ビルド時・`--dev` 時のみ）
- データリポジトリ未取得の場合は以下でフル履歴クローンしてください:

```bash
git clone https://github.com/lexifina/japan-law.git data/japan-law
git clone https://github.com/lexifina/japan-law-caselaw.git data/japan-law-caselaw
```

※ `data/japan-law-caselaw` が未配置でも法令機能単体で起動・動作します。

### 通常起動（推奨）

Docker PostgreSQL（PGroonga）の自動起動、必要に応じた Rust リリースビルド・初回データ投入、`frontend/dist` ビルドを行った上で、Rust サーバーを起動します。

```bash
./start.sh
```

起動後、ブラウザで `http://127.0.0.1:8000/` を開いてください。ポートを変更する場合:

```bash
PORT=8080 POSTGRES_PORT=5433 ./start.sh
```

既定のデータベース接続先:

```text
DATABASE_URL=postgres://lawide:lawide@127.0.0.1:5433/lawide
```

### 開発モード（Frontend HMR 有効）

Docker PostgreSQL + Rust バックエンド（`http://127.0.0.1:8000/`）とフロントエンド（Vite 開発サーバー `http://localhost:5173/`）を同時起動します。`Ctrl+C` で両方まとめて終了します。

```bash
./start.sh --dev
```

### 法令・判例データの最新化（同期）

`data/japan-law`（`main`・`mishiko`）および `data/japan-law-caselaw`（`main`）を `origin` から fast-forward 更新し、`commit-graph`（Bloom filter）を再生成した上で、Rust ネイティブ並列インジェスタ（`lawide-ingest --from-repos`）で PostgreSQL (PGroonga) インデックスを直接更新します（リサーチノート `workspace_projects` / `workspace_annotations` は安全に保持されます）。

```bash
./start.sh --sync
# リポジトリ HEAD が同一でも強制再投入する場合:
./start.sh --sync --force
```

## セキュリティ設定

既定ではループバック（`127.0.0.1`）のみで待ち受ける単一管理者向けローカルアプリです。標準構成のままであれば追加設定は不要です。

| 環境変数 | 既定値 | 説明 |
| --- | --- | --- |
| `HOST` | `127.0.0.1` | 待受アドレス。LAN 等へ公開する場合は TLS 終端のリバースプロキシ配下に置き、下記のホスト名許可を設定してください。 |
| `LAWIDE_ALLOWED_HOSTS` | （なし） | 追加で受け付ける `Host` ヘッダーのホスト名（カンマ区切り、`.example.com` で配下サブドメイン、`*` で検査無効）。IP アドレス直指定・`localhost`・`*.localhost` は常に許可され、それ以外のホスト名は DNS リバインディング対策として `403` になります。 |
| `LAWIDE_ALLOWED_ORIGINS` | （なし） | 状態変更リクエスト（`POST` / `PUT` / `PATCH` / `DELETE`）と CORS を許可する追加オリジン（カンマ区切り、例: `https://law.example.com`）。同一オリジンと Vite 開発サーバー（`:5173` / `:4173`）は常に許可されます。 |
| `LAWIDE_ALLOW_REMOTE_SETUP` | 無効 | `1` を指定すると、ループバック以外（プロキシ経由を含む）からの初回セットアップキー発行を許可します。未設定時は先着のネットワーククライアントによる管理者権限の奪取を防ぐため、ローカルからのみ発行できます。 |
| `LAWIDE_TRUST_PROXY` | 無効 | `1` を指定した場合のみ `X-Forwarded-For` / `X-Real-IP` / `X-Forwarded-Proto` を信頼します。未設定時はセッション記録に実 TCP ピア IP を使用し、偽装ヘッダーを無視します。 |
| `LAWIDE_ROOT_DIR` | 自動検出 | リポジトリルートの明示指定（未指定時はカレントディレクトリまたは実行ファイルの親から自動解決）。 |
| `LAWIDE_DISABLE_AUTH` | 無効 | `1` で認証を無効化します（完全にローカルな利用時のみ）。 |
| `LAWIDE_GIT_TIMEOUT_SECS` | `120` | リクエスト処理中に起動する `git` サブプロセス 1 本あたりの実行時間上限（秒、`0` で無制限）。超過分は強制終了します。 |
| `LAWIDE_GIT_MAX_CONCURRENCY` | CPU 数（4〜16） | 同時に実行する `git` サブプロセス数の上限。 |

その他の主な保護:

- **ブラウザ向け保護**: 全レスポンスに `Content-Security-Policy`（同一オリジンのスクリプト・スタイル・フォント・通信のみ許可）、`X-Frame-Options: DENY`、`X-Content-Type-Options: nosniff`、`Referrer-Policy: no-referrer` 等を付与。セッション Cookie は `HttpOnly; SameSite=Strict`。フォントは同梱（`@fontsource`）のため外部 CDN への通信はありません。
- **ログイン試行制限・Step-Up 再認証・TOTP リプレイ防止**: パスワード・2 段階認証・再認証の失敗は一定回数（既定: 15 分あたり 10 回）で `429` となり、ウィンドウ経過後に解除されます。パスワード変更時は他の全セッションを失効させ、リカバリーキー再発行・WebAuthn (YubiKey) 登録時は現在のパスワード（または 6 桁 TOTP コード）による再認証を要求します。使用済み TOTP タイムステップを記録し、同一 30 秒ウィンドウ内のコードリプレイを防止します。
- **所有者スコープ・リソース上限**: プロジェクト・リサーチ注釈・AI チャット履歴は認証ユーザーごとに分離されます。上流 LLM / 比較法 API の応答サイズ上限（JSON 4 MiB / SSE 行 512 KiB / 合計 2 MiB）、SSE クライアント切断時の生成タスク即時中断、`global_law_cache` の最大件数（500 件）・最大ペイロード（2 MiB）制限を実装しています。
- **AI プロバイダー API キー**: 保存済みキーは、保存時の接続先（または各プロバイダーの公式エンドポイント）にのみ送信されます。接続先 `base_url` を変更する場合は API キーの再入力が必要です。クラウドメタデータ用アドレス（`169.254.169.254` 等）への接続とリダイレクト追従は拒否します。
- **マスターキー**: API キー・TOTP シークレットは `backend-rs/.lawide-master.key`（`LAWIDE_MASTER_KEY_FILE` で変更可）の鍵で AES-256-GCM 暗号化されます。空の鍵ファイルは鍵として受け付けず、エラーになります（`LAWIDE_MASTER_KEY` 環境変数での直接指定も可能）。

> **テスト実行時の保護**: `backend-rs` の PostgreSQL 統合テストは誤って本番データ（`lawide` DB）を破壊しないよう、DB 名が `*_test` / `test_*` でない場合は実行を自動拒否します。統合テストを実行する際は `LAWIDE_TEST_DATABASE_URL=postgres://lawide:lawide@127.0.0.1:5433/lawide_test` のように専用テスト DB を指定してください（純粋なユニットテストは `cargo test --workspace --lib` で DB 不要）。

## キーボードショートカット

| ショートカット (macOS / Windows・Linux) | 動作 |
| --- | --- |
| `⌘K` または `⌘P` (`Ctrl+K` / `Ctrl+P`) | コマンドパレットを開く（法令・条文・判例へクイック移動、`>` で IDE コマンド実行） |
| `⌘⇧F` (`Ctrl+Shift+F`) | PGroonga 全文検索サイドバーを開く |
| `⌘B` (`Ctrl+B`) | 左サイドバーの表示切替 |
| `⌘\` (`Ctrl+\`) | エディタ分割表示（Split View）の切替 |
| `⌘J` (`Ctrl+J`) | 問題パネル（法令 Linter・脆弱性診断ドロワー）の切替 |
| `⌘I` (`Ctrl+I`) | AI 法令・判例アシスタントパネルの切替 |
| `⌥←` / `⌥→` (`Alt+←` / `Alt+→`) | 条文・判例の閲覧履歴を戻る・進む |
| `⌘+Click` (`Ctrl+Click`) | 条文・判例内の参照・定義語リンクを右ペイン（分割表示）で開く |
| `Esc` | コマンドパレットを閉じる |

## データ出典・ライセンス

- **本ソフトウェアのライセンス**: [MIT License](LICENSE)（Copyright © 2026 nktkt）。コントリビューション手順は [CONTRIBUTING.md](CONTRIBUTING.md)、脆弱性報告およびセキュリティ設計は [SECURITY.md](SECURITY.md) を参照してください。
- **法令本文データ**: デジタル庁 [e-Gov 法令検索](https://laws.e-gov.go.jp/)（公共データ利用規約（第1.0版 / PDL1.0）に基づく提供。なお、日本の法令は著作権法第13条第1号により著作権の目的となりません）。
- **法令 Git 履歴・メタデータ・ツール**: [`lexifina/japan-law`](https://github.com/lexifina/japan-law)（CC0 1.0 Public Domain Dedication）。
- **裁判例本文データ**: 裁判所ウェブサイト [裁判例検索](https://www.courts.go.jp/hanrei/search1/index.html)（裁判所の判決・決定等は著作権法第13条第3号により著作権の目的となりません。利用規約: [courts.go.jp 利用規約](https://www.courts.go.jp/app/terms_of_use/)。家事・少年・性犯罪関係およびテキスト層のない PDF は収録対象外）。
- **裁判例 Git 履歴・メタデータ**: [`lexifina/japan-law-caselaw`](https://github.com/lexifina/japan-law-caselaw)（CC0 1.0 Public Domain Dedication）。
- ※ 本アプリが表示する条文・裁判例本文は公開データに基づく参考表示であり、正式な本文は官報および裁判所原本をご確認ください。
