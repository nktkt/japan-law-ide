# `lexifina/japan-law-caselaw` Repository Ground Truth (`CASELAW_NOTES.md`)

Ground-truth inspection of the full-history clone at `data/japan-law-caselaw` for caselaw backend, frontend, and verification.

---

## 1. Clone State, Disk Footprint & Performance Setup

- **Location**: `data/japan-law-caselaw`
- **Remote**: `https://github.com/lexifina/japan-law-caselaw.git`
- **Branch**: `main` (sole branch; `origin/HEAD -> origin/main`)
- **HEAD Commit SHA**: `c9570aa767d74204d7b7f25d4b851218ae11f116` (`2026-12-02 14:01:08 +0000`, `Kind: documentation`)
- **Total Commits**: **59,451** (59,447 judgment commits + 4 documentation commits)
- **Total Tracked Files**: **59,451**
  - **59,447** judgment `.txt` files under `裁判例/`
  - **4** root files: `README.md`, `REPRODUCE.md`, `LICENSE`, `corpus.json`
- **Disk Footprint**:
  - Total working tree + `.git`: **2.7 GB**
  - `.git` object store: **616 MB**
  - Raw UTF-8 `.txt` payload across 59,447 files: **2.126 GB** (avg 35.8 KB / median 11.7 KB / p90 91.2 KB / p99 275.8 KB / min 280 B / max 3.00 MB)
- **Commit-graph Bloom Filter**: Generated via `git commit-graph write --reachable --changed-paths` in **1.38s**.
- **Measured Single-Pass Performance**:
  - `os.walk` over `裁判例/`: **0.69s**
  - `git log --no-merges --format=%H%x1f%ai%x1f%B%x1e` (all 59,451 commits, **without** `--name-only`): **0.46s**
  - `git log --no-merges --name-only --format=%H%x1f%s` (all 59,451 commits, **with** `--name-only`): **1.60s** (27.1 MB stdout)
  - **CRITICAL GOTCHA (`corpus.json`)**: `corpus.json` contains a stale placeholder `"coverage": "0 decisions, ..."` — **do NOT read judgment counts from `corpus.json`**.
- **License & Exclusions** (`LICENSE` / `README.md` / `REPRODUCE.md`):
  - Compilation: CC0 1.0 Universal (`lexifina/japan-law-caselaw`).
  - Source texts: Courts in Japan (`courts.go.jp`) 裁判例検索; judgments are not subject to copyright under Copyright Act Art. 13(iii).
  - Exclusions in upstream corpus: family (`家事`), juvenile (`少年`), sexual-offence (`性犯罪`), and child-welfare cases are excluded; PDFs without an embedded text layer are omitted (no OCR).

---

## 2. Directory Layout, Year Range & Complete Court Inventory (All 77 Courts)

Every judgment file (`59,447 / 59,447`, 100%) lives at **exact path depth 5**:

```text
裁判例/<court>/<YYYY>/<MM>/<YYYY-MM-DD>_<case_no_and_name>_<ID>.txt
```

- **macOS Unicode Normalization**: **0** NFD paths detected (100% NFC).
- **Date Range**: **`1947-09-15`** to **`2026-11-25`** (**80** year directories: `1947` – `2026`, all 4-digit; months `01` – `12`, all 2-digit zero-padded).
- **Pre-1970 Judgments**: **20,524** files (`1947` – `1969`, 34.5% of corpus).
- **Date Consistency**: `0` mismatches between directory `<YYYY>/<MM>`, filename `<YYYY-MM-DD>`, and commit trailer `Judgment-date:`.
- **Court Name Consistency**: `0` mismatches between `<court>` directory name and commit trailer `Court:`.

### Court Group Rollup (100% Coverage — `other = 0`)

> **CRITICAL**: There is **no** directory literally named `最高裁判所`. Supreme Court judgments are split across **4** bench directories (`最高裁判所大法廷`, `最高裁判所第一小法廷`, `最高裁判所第二小法廷`, `最高裁判所第三小法廷`). Normalize `court_group` by prefix/suffix:
> - `court.startswith("最高裁判所")` → `supreme` (`最高裁`)
> - `court == "知的財産高等裁判所"` → `ip_high` (`知財高裁`)
> - `court.endswith("高等裁判所")` → `high` (`高裁`)
> - `court.endswith("地方裁判所")` → `district` (`地裁`)
> - `court.endswith("簡易裁判所")` → `summary` (`簡裁`)
> - fallback → `other` (`その他`)

| `court_group` | Label | # Court Dirs | Judgment Count | Share |
| --- | --- | ---: | ---: | ---: |
| `supreme` | 最高裁 | 4 | **27,900** | 46.9% |
| `district` | 地裁 | 51 | **16,387** | 27.6% |
| `high` | 高裁 | 8 | **8,605** | 14.5% |
| `ip_high` | 知財高裁 | 1 | **6,423** | 10.8% |
| `summary` | 簡裁 | 13 | **132** | 0.2% |
| `other` | その他 | 0 | **0** | 0.0% |
| **Total** | | **77** | **59,447** | **100.0%** |

### Complete Table of All 77 `<court>` Directories

#### `supreme` — 最高裁 (4 directories, 27,900 cases)

| Court Directory (`<court>`) | Files |
| --- | ---: |
| `最高裁判所第三小法廷` | 9,461 |
| `最高裁判所第二小法廷` | 9,091 |
| `最高裁判所第一小法廷` | 8,519 |
| `最高裁判所大法廷` | 829 |

#### `ip_high` — 知財高裁 (1 directory, 6,423 cases)

| Court Directory (`<court>`) | Files |
| --- | ---: |
| `知的財産高等裁判所` | 6,423 |

#### `high` — 高裁 (8 directories, 8,605 cases)

| Court Directory (`<court>`) | Files |
| --- | ---: |
| `東京高等裁判所` | 5,299 |
| `大阪高等裁判所` | 1,214 |
| `名古屋高等裁判所` | 650 |
| `福岡高等裁判所` | 506 |
| `広島高等裁判所` | 439 |
| `仙台高等裁判所` | 200 |
| `札幌高等裁判所` | 164 |
| `高松高等裁判所` | 133 |

#### `district` — 地裁 (51 directories, 16,387 cases)

*(Note: Both modern `さいたま地方裁判所` and historical pre-2001 `浦和地方裁判所` exist as separate directories.)*

| Court Directory (`<court>`) | Files | Court Directory (`<court>`) | Files | Court Directory (`<court>`) | Files |
| --- | ---: | --- | ---: | --- | ---: |
| `東京地方裁判所` | 6,364 | `甲府地方裁判所` | 139 | `長崎地方裁判所` | 68 |
| `大阪地方裁判所` | 2,497 | `岐阜地方裁判所` | 137 | `宇都宮地方裁判所` | 67 |
| `名古屋地方裁判所` | 944 | `津地方裁判所` | 113 | `徳島地方裁判所` | 64 |
| `神戸地方裁判所` | 834 | `青森地方裁判所` | 110 | `佐賀地方裁判所` | 63 |
| `福岡地方裁判所` | 512 | `松山地方裁判所` | 107 | `長野地方裁判所` | 60 |
| `札幌地方裁判所` | 495 | `奈良地方裁判所` | 102 | `秋田地方裁判所` | 57 |
| `京都地方裁判所` | 435 | `前橋地方裁判所` | 100 | `富山地方裁判所` | 52 |
| `横浜地方裁判所` | 340 | `那覇地方裁判所` | 93 | `浦和地方裁判所` | 51 |
| `さいたま地方裁判所` | 298 | `熊本地方裁判所` | 87 | `福井地方裁判所` | 47 |
| `広島地方裁判所` | 266 | `大津地方裁判所` | 86 | `高松地方裁判所` | 47 |
| `千葉地方裁判所` | 255 | `福島地方裁判所` | 86 | `函館地方裁判所` | 47 |
| `仙台地方裁判所` | 220 | `高知地方裁判所` | 86 | `金沢地方裁判所` | 39 |
| `静岡地方裁判所` | 152 | `新潟地方裁判所` | 79 | `宮崎地方裁判所` | 38 |
| `岡山地方裁判所` | 144 | `水戸地方裁判所` | 79 | `鳥取地方裁判所` | 36 |
| `大分地方裁判所` | 139 | `山口地方裁判所` | 79 | `盛岡地方裁判所` | 34 |
| | | `鹿児島地方裁判所` | 77 | `山形地方裁判所` | 33 |
| | | `和歌山地方裁判所` | 70 | `釧路地方裁判所` | 29 |
| | | | | `松江地方裁判所` | 20 |
| | | | | `旭川地方裁判所` | 10 |

#### `summary` — 簡裁 (13 directories, 132 cases)

| Court Directory (`<court>`) | Files | Court Directory (`<court>`) | Files |
| --- | ---: | --- | ---: |
| `東京簡易裁判所` | 91 | `那覇簡易裁判所` | 1 |
| `名古屋簡易裁判所` | 26 | `長崎簡易裁判所` | 1 |
| `青梅簡易裁判所` | 4 | `栃木簡易裁判所` | 1 |
| `立川簡易裁判所` | 2 | `高岡簡易裁判所` | 1 |
| `甲府簡易裁判所` | 1 | `福井簡易裁判所` | 1 |
| `川崎簡易裁判所` | 1 | `札幌簡易裁判所` | 1 |
| | | `柏原簡易裁判所` | 1 |

---

## 3. Git Commit Message Structure & Trailers (CRITICAL for `@caselaw-backend`)

### Do Commit Messages Contain Metadata NOT in `.txt` Files? — **YES!**

Running a single `git log --no-merges --format=%H%x1f%B%x1e` pass takes only **0.46 seconds** for all 59,451 commits and yields structured metadata that is **cleaner or missing from `.txt` files / filenames**:

1. **Untruncated `Case-number:` + `case_name`**:
   - In **54,502 / 59,447** commits, `Case-number:` holds `<case_no> <case_name>` separated by a single ASCII space (e.g., `令和8(ネ)10068 著作権侵害に基づく損害賠償、損害賠償請求控訴事件`).
   - In **238 cases**, the `.txt` filename truncates long case names around ~80 chars, while the commit `Case-number:` trailer preserves the **full untruncated case name**.
   - In **4,945 cases**, `Case-number:` has only `<case_no>` (no space, e.g., `平成5(ヨ)702`); for these, `case_name` can optionally be extracted from the top lines of `.txt` or left empty.
   - In **1 single case** (`ID=9`), `Case-number:` has no era-year number at all and contains only the case name (`新株予約権発行差止仮処分決定認可決定に対する保全抗告(付更正決定)`).
2. **Exact Official URLs**: Both `Source:` (HTML page) and `Source-file:` (PDF) are present in **59,447 / 59,447** judgment commits.
3. **Commit SHA (`commit_sha`)**: Needed for `CaseSummary.commit_sha` and on-demand `commit_message` in `GET /api/case`.
4. **1:1 Join by `<ID>` WITHOUT `--name-only`**: Extracting `<ID>` from `Source-file: .../hanrei-pdf-(\d+)\.pdf` maps **59,447 / 59,447** commits 1:1 to filesystem `.txt` files (`0` missing, `0` duplicates), avoiding the slower `--name-only` diff walk!
5. **No `Summary:` or `Statutes:` trailers exist**: Summaries and statute citations must be extracted from the `.txt` body.

### Exhaustive Trailer Inventory Across All 59,451 Commits

| Trailer Key | Count | Value Format / Notes |
| --- | ---: | --- |
| `Court:` | 59,447 | Exact court name (100% identical to `<court>` directory) |
| `Case-number:` | 59,447 | `<case_no>` or `<case_no> <case_name>` (untruncated) |
| `Judgment-date:` | 59,447 | `YYYY-MM-DD` (true decision date even for pre-1970 judgments!) |
| `Source:` | 59,447 | `https://www.courts.go.jp/hanrei/<ID>/` (100% uniform) |
| `Source-file:` | 59,447 | `https://www.courts.go.jp/assets/hanrei/hanrei-pdf-<ID>.pdf` (100% uniform) |
| `Source-status:` | 59,447 | Always `official publication (Courts in Japan)` |
| `Text-source:` | 59,447 | Always `publisher PDF text layer` |
| `Kind:` | 4 | Always `documentation` (the 4 non-judgment commits) |

> **Pre-1970 Date Gotcha**: Commits before `1970-01-01` (20,524 judgments) have their Git `AuthorDate`/`CommitDate` clamped to `1970-01-01 12:00:00 +0900`, with `(judgment day YYYY-MM-DD)` appended to the subject line. **Always use `Judgment-date:` (or the filename date), NEVER `%ai`/`%ci`!**

### 6 Real Judgment Commits (Verbatim)

```text
=== 1. IP High Court (2026, 審決取消) ===
commit be6579cffecdd2d47107946f29d81676e5d23153
AuthorDate: 2026-10-14 12:00:00 +0900

知的財産高等裁判所 令和8年10月14日 令和7(行ケ)10013 審決取消請求事件

Court: 知的財産高等裁判所
Case-number: 令和7(行ケ)10013 審決取消請求事件
Judgment-date: 2026-10-14
Source: https://www.courts.go.jp/hanrei/97274/
Source-file: https://www.courts.go.jp/assets/hanrei/hanrei-pdf-97274.pdf
Source-status: official publication (Courts in Japan)
Text-source: publisher PDF text layer

=== 2. IP High Court (2026, Copyright Civil Appeal) ===
commit 0224f93a857407b22eaef98dd2137ac564bda4f0
AuthorDate: 2026-11-11 12:00:00 +0900

知的財産高等裁判所 令和8年11月11日 令和8(ネ)10068 著作権侵害に基づく損害賠償、損害賠償請求控訴事件

Court: 知的財産高等裁判所
Case-number: 令和8(ネ)10068 著作権侵害に基づく損害賠償、損害賠償請求控訴事件
Judgment-date: 2026-11-11
Source: https://www.courts.go.jp/hanrei/97361/
Source-file: https://www.courts.go.jp/assets/hanrei/hanrei-pdf-97361.pdf
Source-status: official publication (Courts in Japan)
Text-source: publisher PDF text layer

=== 3. District Court (2026, Provisional Injunction) ===
commit c48816607053cacb4fb06604206ad2eb30f9cc26
AuthorDate: 2026-09-28 12:00:00 +0900

松山地方裁判所 令和8年9月28日 令和8(ヨ)20 秋祭り参加禁止等仮処分命令申立事件

Court: 松山地方裁判所
Case-number: 令和8(ヨ)20 秋祭り参加禁止等仮処分命令申立事件
Judgment-date: 2026-09-28
Source: https://www.courts.go.jp/hanrei/97350/
Source-file: https://www.courts.go.jp/assets/hanrei/hanrei-pdf-97350.pdf
Source-status: official publication (Courts in Japan)
Text-source: publisher PDF text layer

=== 4. Supreme Court First Petty Bench (Pre-1970: 1947-09-15, earliest judgment!) ===
commit 0269cd7c7e56eeac66cd9256f7889653655af5fc
AuthorDate: 1970-01-01 12:00:00 +0900

最高裁判所第一小法廷 昭和22年9月15日 昭和22(選)2 参議院議員選挙無効 (judgment day 1947-09-15)

Court: 最高裁判所第一小法廷
Case-number: 昭和22(選)2 参議院議員選挙無効
Judgment-date: 1947-09-15
Source: https://www.courts.go.jp/hanrei/76154/
Source-file: https://www.courts.go.jp/assets/hanrei/hanrei-pdf-76154.pdf
Source-status: official publication (Courts in Japan)
Text-source: publisher PDF text layer

=== 5. Supreme Court Grand Bench (2026, Constitutional Election Case) ===
commit 1e86200a3e24...
AuthorDate: 2026-11-11 12:00:00 +0900

最高裁判所大法廷 令和8年11月11日 令和8(行ツ)36 選挙無効請求事件

Court: 最高裁判所大法廷
Case-number: 令和8(行ツ)36 選挙無効請求事件
Judgment-date: 2026-11-11
Source: https://www.courts.go.jp/hanrei/97268/
Source-file: https://www.courts.go.jp/assets/hanrei/hanrei-pdf-97268.pdf
Source-status: official publication (Courts in Japan)
Text-source: publisher PDF text layer

=== 6. Supreme Court First Petty Bench (2024, Civil Tort + Companies Act) ===
commit 4f117c0cec88...
AuthorDate: 2024-07-08 12:00:00 +0900

最高裁判所第一小法廷 令和6年7月8日 令和4(受)1780 退職慰労金等請求事件

Court: 最高裁判所第一小法廷
Case-number: 令和4(受)1780 退職慰労金等請求事件
Judgment-date: 2024-07-08
Source: https://www.courts.go.jp/hanrei/93176/
Source-file: https://www.courts.go.jp/assets/hanrei/hanrei-pdf-93176.pdf
Source-status: official publication (Courts in Japan)
Text-source: publisher PDF text layer
```

---

## 4. Filename Pattern, ID Format & URL Construction

### Exact Filename Regex

**59,447 / 59,447 (100%)** match:

```regex
^(\d{4}-\d{2}-\d{2})_(.+)_(\d+)\.txt$
```

- **Group 1 (`decision_date`)**: `YYYY-MM-DD` (always matches `<YYYY>/<MM>` directory and `Judgment-date:` trailer).
- **Group 2 (`middle`)**: Sanitized `<case_no>` or `<case_no>_<case_name>` (spaces replaced with `_`, truncated at ~80 chars in 238 files; **0** spaces and **0** full-width alphanumerics/parens appear in any filename).
  - **Parser caution**: Because Group 2 itself contains `_` (between `<case_no>` and `<case_name>`, and sometimes inside `<case_name>` like `(変更後の訴因_...)` or `(通称_...)`), always split on the **first** `_` and **last** `_` (using the greedy regex above), NEVER `filename.split("_")`!
- **Group 3 (`case_id`)**: Unpadded decimal integer (`1` to `5` digits — **0** leading zeros!):
  - Digit-length distribution: `1 digit: 7`, `2 digits: 40`, `3 digits: 54`, `4 digits: 4,148`, `5 digits: 55,198`.
  - **100% globally unique** across all 59,447 files (`0` duplicate IDs).

### Official `courts.go.jp` URL Construction

Given `<ID>` (unpadded integer string, e.g., `"97274"`, `"9"`, `"76154"`):
- **Official PDF URL (`source_url`)**: `https://www.courts.go.jp/assets/hanrei/hanrei-pdf-<ID>.pdf`
- **Official Case Page URL**: `https://www.courts.go.jp/hanrei/<ID>/`
- Verified 100% exact against `Source-file:` and `Source:` trailers across all 59,447 commits (and `REPRODUCE.md`).

### 10 Real Filename Examples (Including Edge Cases)

| Case / Edge Type | Exact Repo-Relative Path |
| --- | --- |
| Standard Supreme Court (modern) | `裁判例/最高裁判所第一小法廷/2024/07/2024-07-08_令和4(受)1780_退職慰労金等請求事件_93176.txt` |
| Supreme Court Grand Bench | `裁判例/最高裁判所大法廷/2026/11/2026-11-11_令和8(行ツ)36_選挙無効請求事件_97268.txt` |
| Earliest pre-1970 (1947) | `裁判例/最高裁判所第一小法廷/1947/09/1947-09-15_昭和22(選)2_参議院議員選挙無効_76154.txt` |
| IP High Court | `裁判例/知的財産高等裁判所/2025/03/2025-03-03_令和6(ラ)10006_商標使用禁止仮処分命令申立却下決定に対する即時抗告事件_93887.txt` |
| No case name in filename/trailer (4,945 cases) | `裁判例/千葉地方裁判所/2008/01/2008-01-23_平成19(む)1382_38624.txt` |
| Truncated long case name (238 cases; full name in commit trailer!) | `裁判例/千葉地方裁判所/2013/11/2013-11-08_平成25(わ)1111_携帯音声通信事業者による契約者等の本人確認等及び携帯音声通信役務の不正な利用の防止に関する法律違反,特定電子メールの送信の適正化等に関す_83976.txt` |
| Extra `_` & commas/parens inside case name | `裁判例/東京地方裁判所/2005/09/2005-09-26_平成17(レ)183_賃金請求控訴事件(通称_大国自動車交通割増賃金請求)_34613.txt` |
| **Sole case without era-year case_no** (`ID=9`, 1-digit ID!) | `裁判例/東京高等裁判所/2005/06/2005-06-20_新株予約権発行差止仮処分決定認可決定に対する保全抗告(付更正決定)_9.txt` |
| Special prefix before symbol (`特(わ)`, `新(つ)`) | `裁判例/最高裁判所第二小法廷/1950/04/1950-04-28_昭和24新(つ)18_昭和二二年勅令第三一一号違反等被告事件について公判廷においてした決定に対する特別抗告_55512.txt` |
| Duplicate `case_no` across `courts.go.jp` collections (220 keys) | `裁判例/最高裁判所第二小法廷/2000/03/2000-03-31_平成8(オ)1026_日本電信電話年休_18836.txt` **and** `裁判例/最高裁判所第二小法廷/2000/03/2000-03-31_平成8(オ)1026_譴責処分無効確認等請求事件_52580.txt` |

> **Duplicate Decision Quirk**: `courts.go.jp` occasionally publishes the exact same judgment under two different IDs (e.g., once in the Labor Cases collection with a nickname like `日本電信電話年休` (`18836`) and once in the Supreme Court collection as `譴責処分無効確認等請求事件` (`52580`), or consolidated mass litigation like `平成28(ワ)29490_職務発明対価請求事件` appearing 11 times for different plaintiffs/dates). `case_id` is always the authoritative primary key.

---

## 5. Judgment `.txt` Structure, PDF Artifacts & Section Parsing

Inspected across 6 representative judgments (`最高裁判所大法廷` `97268`, `最高裁判所第一小法廷` `93006` & 1955 `57335`, `知的財産高等裁判所` `93887`, `東京高等裁判所` `95757`, `東京地方裁判所` `92961`, `東京簡易裁判所` `36601`) plus a 10% corpus scan (5,945 files):

### Encoding & PDF Text-Layer Hygiene

- **Encoding**: 100% valid UTF-8, LF (`\n`) line endings (`0` CRLF).
- **Control characters to sanitize**: Rare PDF extraction artifacts exist — in the 10% sample, **3** files had `\x00` (NUL bytes) and **15** files had `\x0c` (form feeds). Strip `\x00` (and normalize `\x0c` to blank/newline) before SQLite FTS5 indexing and JSON serialization.
- **File size outliers**: Largest judgments reach **2.5–3.0 MB (up to 41,088 lines)** (e.g., `82125` 原爆症認定集団訴訟 3.00 MB, `89602` 福島第一原発事故 2.59 MB). Truncate/cap or stream FTS5/citation scanning prudently if needed, and keep `GET /api/case` line-parsing fast (`O(n)` regex).

### Real Structural Patterns Across Courts

1. **Supreme Court (Modern & Pre-1970)**:
   - Modern (`93006`, `97268`): Starts with `- 1 -`, then centered/spaced `主     文` and `理     由` on single lines. **Quirk**: The PDF text layer places the Page-1 header/caption block (`令和８年（行ツ）第３６号 ... \n 令和８年１１月１１日 大法廷判決`) at the **bottom of page 1** (lines 25–27, right above `- 2 -`), NOT at line 1!
   - Pre-1970 (`57335`): Starts directly with full-width indented `　　　　　　　　　主　　　　文` and `　　　　　　　　　理　　　　由`, with `- 1 -` at page breaks and no `判決` title line at top.
2. **IP High Court (`93887`), High Courts (`95757`), District Courts (`92961`), Summary Courts (`36601`)**:
   - **CRITICAL PDF ARTIFACT — Vertically Split Single-Character Headings**:
     Justified court-template headings (`主文`, `理由`, `事実及び理由`, `判決`, `決定`) are very frequently emitted as **consecutive 1-character lines**:
     ```text
     223 | 判
     224 | 決
     ...
     230 | 主
     231 | 文
     ...
     169 | 事
     170 | 実
     171 | 及
     172 | び
     173 | 理
     174 | 由
     ```
     **Parser recommendation for `sections[]` and `decision_type`**: Match BOTH single-line (`^\s*主\s*文\s*$`, `^\s*理\s*由\s*$`, `^\s*事\s*実\s*及\s*び\s*理\s*由\s*$`, `^\s*判\s*決\s*$`, `^\s*決\s*定\s*$`) **AND** consecutive 1-char stripped lines joining to `"主文"`, `"理由"`, `"事実及び理由"`, `"事実"`, `"判決"`, `"決定"`, `"命令"`, `"別紙"` (recording the starting `line_no`!).
   - **Margin Line-Number & Page-Number Lines (`kind: "meta"`)**:
     - Page markers: `^\s*[-－―]\s*\d+\s*[-－―]\s*$` (present in ~60% of files, e.g., `- 1 -`, `-1-`).
     - Court-paper left-margin line numbers in High/District Court PDFs: standalone `5`, `10`, `15`, `20`, `25` and page digits `1`, `2`, ... (see `95757`, `92961`). Classifying standalone `^\s*(?:[-－―]\s*\d+\s*[-－―]|\d{1,3})\s*$` as `kind: "meta"` keeps `CaseViewer` visually clean without shifting raw `line_no`!
   - **Sub-sections (`level: 2`)**:
     - `第１ 請求`, `第２ 事案の概要`, `第３ 当裁判所の判断`, `第４ 結論` (full-width `第１`..`第９`, ASCII `第1`..`第9`, or kanji `第一`..`第十`, matching `^\s*第[０-９0-9一二三四五六七八九十]+[\s　]+\S+`).
     - Note in `36601` (`東京簡易裁判所`), even `第１\n請\n求` can split across lines.
   - **Summary Extraction (`CaseSummary.summary`)**:
     - Skip leading blank lines, page/margin numbers, court/party metadata headers, and `主文` heading; take the first ~140–200 chars of `主文` +/or the opening sentence of `理由` / `事案の概要` (`本件は、...`) — stripping page markers and collapsing newlines!

### Decision Type Inference (`判決` / `決定` / `命令`)

From 5,945 sampled files:
- Check top 40 lines (including 1-char vertical join) + page-1 footer block (lines 1–60) for `判決` (e.g., `判決言渡`, `第一小法廷判決`, `大法廷判決`, standalone `判決`), `決定` (`決定`, `小法廷決定`), `命令`.
- Fallback from case symbol when not explicit in top lines: symbols like `(し)`, `(ク)`, `(許)`, `(ラ)`, `(ヨ)`, `(行ク)`, `(行ス)`, `(行フ)`, `(行ト)`, `(行タ)`, `(く)`, `(モ)` are overwhelmingly `決定`; `(オ)`, `(受)`, `(ワ)`, `(ネ)`, `(あ)`, `(わ)`, `(う)`, `(行ウ)`, `(行コ)`, `(行ケ)`, `(行ツ)`, `(行ヒ)` are overwhelmingly `判決`.

---

## 6. Statute Citation Syntax in Real Judgments (CRITICAL for Cross-Linking!)

Across modern (`2001+`) and historical (`1947–2000`) judgments, statute citations differ sharply from statutory text in `japan-law`:

### 6.1 Article Number Formats Observed

| Format | Era / Prevalence | Real Corpus Examples |
| --- | --- | --- |
| **Full-width Arabic, NO `第`** | **Dominant in 2001+ judgments (~42% of all files)** | `民法７０９条`, `憲法１４条１項`, `会社法４２３条１項`, `刑法２４６条の２`, `著作権法１１４条の３第２項`, `労働基準法３７条`, `公職選挙法１４条` |
| **Positional Kanji WITHOUT `十`/`百` (often NO `第`)** | **Dominant in 1947–2000 judgments!** | `民法七〇九条` (=709), `労働基準法三九条三項` (=39), `労働基準法二六条` (=26), `公職選挙法二〇五条` (=205), `刑事訴訟法第三九七条` (=397) |
| **Traditional Kanji (`十`/`百`)** | Older & occasional modern | `警察法第五条`, `整備法第二条`, `民法第七百九条` |
| **Full-width Arabic WITH `第`** | Occasional | `不正競争防止法第２条`, `地方自治法第２５１条の５`, `労働基準法第３６条` |
| **ASCII Arabic (with optional PDF space!)** | Modern District Courts (`92961`) | `法5 条1 項`, `法2 条3 号`, `民法709条` |
| **Relative / Short-Form (`同法`, `法`, `同条`)** | **Very frequent** (`同法`: 27% of files, `法X条`: 17%) | `特定電気通信役務提供者の...法律（以下「法」という。）5 条1 項` → later `法2 条3 号`; `道路交通法２２条１項` → `同法１２５条１項`, `同法施行令１１条` |
| **Comma-Chained Articles** | Very frequent | `民法７０９条、７１９条`, `道路交通法２２条１項、４条１項、１１８条１項１号`, `刑訴法４６３条１項、３３８条４号` |
| **Parenthetical Bare Article** | Occasional (older SC) | `公職選挙法によれば、...（六四条）...（六九条）` |
| **Amended / Former Law Prefix** | Common (`~2.5%`) | `改正前の優生保護法１条`, `旧区画審設置法３条`, `平成１７年法律第８７号による改正前の商法２５４条の３` |
| **PDF Line-Wrap Split** | Common! | `刑訴法４\n６３条１項` (`93006` L20–21), `同法１\n２８条` (`93006` L17–18), `憲\n法` |

> **Parser Recommendations for `@caselaw-backend`**:
> 1. **Positional Kanji Parser**: Handle BOTH traditional kanji (`七百九` → `709`, `三十九` → `39`) AND positional digit-by-digit kanji (`七〇九` → `709`, `三九` → `39`, `二〇五` → `205`, `三九七` → `397`). Rule: if a kanji numeral string contains `〇` OR has ≥2 characters from `[一二三四五六七八九〇]` with NO `[十百千]`, parse digit-by-digit!
> 2. **Optional `第` + Full-width/ASCII Digits + Branch `のN`**: Match `(?:第\s*)?([０-９0-9一二三四五六七八九十百千〇]+)\s*条(?:\s*の\s*([０-９0-9一二三四五六七八九十〇]+))?` (normalizing `０-９` → `0-9`, and mapping e.g. `246条の2` → `art-246-2.md` if present in `japan-law`, falling back to `art-246.md` or law-level).
> 3. **Line-Wrapped Citations (Index vs Display)**:
>    - For **indexing `case_statute_refs`** (so `GET /api/article/cases` doesn't miss `刑訴法４\n６３条`), also run citation extraction on a whitespace/newline-bridged view (stripping `\n` inside digits/law names, while keeping page markers `- N -` stripped).
>    - For **display `lines[].spans[]`**, emit spans strictly within each single line so `line.text[start:end] == span.text` with zero overlaps!
> 4. **CRITICAL Anti-False-Positive Boundary Rule**:
>    - Always require a **non-kanji boundary before the law name** (e.g., `(?<![一-龥々ヶ])`) and match **longest title/alias first**!
>    - Real traps found in this corpus:
>      - `行政機関個人情報保護法４５条` / `独立行政法人等の保有する個人情報の保護に関する法律２条` MUST NOT falsely match `個人情報保護法` (`act/2003/057`)!
>      - `健康保険法` / `雇用保険法` / `国民健康保険法` / `労働者災害補償保険法` MUST NOT falsely match `保険法`!
>      - `地方公務員法` MUST NOT falsely match `公務員法`!
> 5. **Context-Scoped `同法` and `（以下「法」という。）` Resolution**:
>    - Track `last_resolved_law` for `同法XX条` and parse `(<LawTitle>)（以下「(法|[^」]{1,10})」という。）` definitions at document level so `法５条１項` resolves cleanly!

### 6.2 High-Frequency Court Statute Abbreviations → Verified `japan-law` `law_path`s

Measured from a 10% corpus sample (5,945 files — multiply counts by ~10 for corpus-wide mentions). Courts use these abbreviations **constantly without defining them**:

| Court Abbreviation / Name | 10%-Sample Mentions | Official Title in `data/japan-law` | Verified `law_path` |
| --- | ---: | --- | --- |
| `憲法` | 3,688 | 日本国憲法 | `constitution/1946` |
| `民法` | 2,084 | 民法 | `act/1896/089` |
| `刑法` | 1,215 | 刑法 | `act/1907/045` |
| `刑訴法` *(3.6× more common than full name!)* | 975 | 刑事訴訟法 | `act/1948/131` |
| `民訴法` *(more common than full name!)* | 916 | 民事訴訟法 | `act/1996/109` |
| `商法` | 397 | 商法 | `act/1899/048` |
| `会社法` | 321 | 会社法 | `act/2005/086` |
| `不競法` | 318 | 不正競争防止法 | `act/1993/047` |
| `行訴法` | 230 | 行政事件訴訟法 | `act/1962/139` |
| `入管法` | 216 | 出入国管理及び難民認定法 | `cabinet-order/1951/319` |
| `地自法` / `自治法` | 216 | 地方自治法 | `act/1947/067` |
| `国賠法` | 203 | 国家賠償法 | `act/1947/125` |
| `地公法` | 165 | 地方公務員法 | `act/1950/261` |
| `労基法` | 130 | 労働基準法 | `act/1947/049` |
| `国公法` | 106 | 国家公務員法 | `act/1947/120` |
| `金商法` | 97 | 金融商品取引法 | `act/1948/025` |
| `道交法` | 86 | 道路交通法 | `act/1960/105` |
| `プロバイダ責任制限法` / `特定電気通信役務提供者の損害賠償責任の制限及び発信者情報の開示に関する法律` | 68 | 特定電気通信による情報の流通によって発生する権利侵害等への対処に関する法律 *(renamed 2024/2025!)* | `act/2001/137` |
| `公選法` | 62 | 公職選挙法 | `act/1950/100` |
| `労契法` | — | 労働契約法 | `act/2007/128` |
| `労組法` | — | 労働組合法 | `act/1949/174` |
| `独禁法` / `独占禁止法` / `私的独占の禁止及び公正取引の確保に関する法律` | — | 昭和二十二年法律第五十四号（私的独占の禁止及び公正取引の確保に関する法律） *(note prefix in `laws.json`!)* | `act/1947/054` |
| `個人情報保護法` | — | 個人情報の保護に関する法律 | `act/2003/057` |
| `行手法` | — | 行政手続法 | `act/1993/088` |
| `行審法` | — | 行政不服審査法 | `act/2014/068` |
| `民執法` | — | 民事執行法 | `act/1979/004` |
| `民保法` | — | 民事保全法 | `act/1989/091` |
| `税通法` | — | 国税通則法 | `act/1962/066` |
| `特許法` / `商標法` / `著作権法` / `意匠法` | 4,410 / 2,486 / 796 / 272 | (exact titles match) | `act/1959/121`, `act/1959/127`, `act/1970/048`, `act/1959/125` |

---

## 7. Case Category (`case_type`) Classification from `<case_no>` Symbols & Metadata

Every single one of the **59,447** judgments has a parenthesized symbol (75 distinct symbols across the entire corpus; `0` missing, with only `ID=9` having `(付更正決定)` instead of a standard docket symbol).

### Recommended Deterministic Precedence Order

1. **`その他` (Special / Judicial Discipline / Courtroom Order / Medical Observation)** — check these 5 symbols first so `分` (`裁判官に対する懲戒申立て事件`) doesn't get misclassified as labor by `懲戒`:
   - `秩ち` (24), `医へ` (9), `医ほ` (2), `分` (2), `秩ほ` (1) → **38 cases**
2. **`刑事` (All Hiragana Court Symbols — standard `事件の符号に関する規程`)**:
   - `あ` (10,103), `れ` (3,614), `わ` (3,089), `し` (955), `う` (623), `す` (293), `さ` (210), `む` (112), `き` (70), `く` (68), `つ` (58), `み` (49), `た` (23), `ろ` (16), `も` (14), `ひ` (12), `ね` (8), `そ` (8), `お` (7), `せ` (5), `け` (4), `ゆ` (2), `め` (2), `を` (1) → **19,346 cases (32.5%)**
3. **`知財` (Intellectual Property)**:
   - `court == "知的財産高等裁判所"` (6,423 cases: `行ケ` 4,896, `ネ` 1,437, `行コ` 59, `ラ` 25, `ム` 3, `行タ` 2, `ウ` 1) **OR** `case_name` matches `特許|商標|著作権|意匠|不正競争|審決取消|職務発明|実用新案|育成者権|回路配置` (non-criminal) → **9,315 cases (15.7%)**
4. **`労働` (Labor & Employment)**:
   - Non-criminal, non-IP, non-special cases whose `case_name` matches `労働|解雇|賃金|残業|割増賃金|退職金|退職手当|懲戒|雇止|労災|安全配慮|不当労働行為|団体交渉|整理解雇|有給休暇|年休|就業規則|配転|出向|降格|降職|雇用|雇傭|けん責|譴責` → **1,165 cases (2.0%)**
5. **`行政` (Administrative — `行*` prefix + `選`)**:
   - `行ケ` (7,937 total; 3,041 non-IP), `行ウ` (4,359), `行コ` (2,667), `行ツ` (946), `行ヒ` (318), `行ク` (233), `行ス` (126), `行` (30), `行フ` (30), `行タ` (17), `行ナ` (13), `行ト` (12), `行ニ` (2), `行オ` (1), `行ソ` (1), `選` (1) → **10,559 cases (17.8%)**
6. **`民事` (Civil — All Katakana & Civil-Kanji Symbols)**:
   - `オ` (9,574), `ワ` (8,129), `ネ` (3,452), `ク` (633), `受` (602), `ヨ` (272), `許` (134), `ハ` (108), `ラ` (95), `テ` (76), `レ` (72), `マ` (65), `ヤ` (65), `モ` (40), `ホ` (12), `ウ` (8), `手ワ` (5), `モ甲` (4), `ソ` (3), `ヒ` (3), `ム` (3), `ヘ` (3), `ミ` (2), `上告` (2), `ニ` (2), `ア` (2), `ヲ` (1), `ツ` (1), `サ` (1), `付更正決定` (1, `ID=9`) → **19,024 cases (32.0%)**

---

## 8. Verified Sample Judgments for Flagship Statute Cross-Linking & E2E Testing

Every entry below was directly verified against the cloned `.txt` file, Git commit trailers, and `data/japan-law/` target `law_path`:

| Flagship Statute (`law_path` / `file`) | `case_id` | Decision Date | Court | `case_no` / `case_name` | Exact Citation Text in `.txt` | Repo-Relative `path` |
| --- | --- | --- | --- | --- | --- | --- |
| **民法709条** (`act/1896/089`, `art-709.md`) | `87281` | `2017-12-06` | `最高裁判所大法廷` | `平成26(オ)1130` 受信契約締結承諾等請求事件 | `民法７０９条` | `裁判例/最高裁判所大法廷/2017/12/2017-12-06_平成26(オ)1130_受信契約締結承諾等請求事件_87281.txt` |
| **民法709条 + 719条** (`act/1896/089`, `art-709.md`) | `92426` | `2023-10-16` | `最高裁判所第一小法廷` | `令和4(受)648` 損害賠償請求事件 | `民法７０９条、７１９条` | `裁判例/最高裁判所第一小法廷/2023/10/2023-10-16_令和4(受)648_損害賠償請求事件_92426.txt` |
| **民法709条 + 会社法350条** (`act/1896/089`, `art-709.md`) | `93176` | `2024-07-08` | `最高裁判所第一小法廷` | `令和4(受)1780` 退職慰労金等請求事件 | `民法７０９条` / `会社法３５０条` | `裁判例/最高裁判所第一小法廷/2024/07/2024-07-08_令和4(受)1780_退職慰労金等請求事件_93176.txt` |
| **民法709条 (positional kanji)** (`act/1896/089`, `art-709.md`) | `54227` | `1981-12-16` | `最高裁判所大法廷` | `昭和51(オ)395` 大阪国際空港夜間飛行禁止等 | `民法七〇九条` / `国家賠償法一条一項` | `裁判例/最高裁判所大法廷/1981/12/1981-12-16_昭和51(オ)395_大阪国際空港夜間飛行禁止等_54227.txt` |
| **労働基準法39条 (SC)** (`act/1947/049`, `art-039.md`) | `62887` | `1986-12-18` | `最高裁判所第一小法廷` | `昭和57(行ツ)166` 懲戒処分取消 | `労働基準法三九条三項` | `裁判例/最高裁判所第一小法廷/1986/12/1986-12-18_昭和57(行ツ)166_懲戒処分取消_62887.txt` |
| **労働基準法39条 (SC NTT年休)** (`act/1947/049`, `art-039.md`) | `52580` | `2000-03-31` | `最高裁判所第二小法廷` | `平成8(オ)1026` 譴責処分無効確認等請求事件 | `労働基準法三九条四項` | `裁判例/最高裁判所第二小法廷/2000/03/2000-03-31_平成8(オ)1026_譴責処分無効確認等請求事件_52580.txt` |
| **労働基準法39条 (modern `労基法`)** (`act/1947/049`, `art-039.md`) | `93872` | `2025-01-30` | `大阪地方裁判所` | `令和5(ワ)1187` 地位確認等請求事件 | `労基法３９条` | `裁判例/大阪地方裁判所/2025/01/2025-01-30_令和5(ワ)1187_地位確認等請求事件_93872.txt` |
| **労働基準法37条 (SC 2023)** (`act/1947/049`, `art-037.md`) | `91858` | `2023-03-10` | `最高裁判所第二小法廷` | `令和4(受)1019` 未払賃金等請求事件 | `労働基準法３７条` | `裁判例/最高裁判所第二小法廷/2023/03/2023-03-10_令和4(受)1019_未払賃金等請求事件_91858.txt` |
| **日本国憲法14条 + 公選法14条** (`constitution/1946`, `art-014.md`) | `97268` | `2026-11-11` | `最高裁判所大法廷` | `令和8(行ツ)36` 選挙無効請求事件 | `憲法１４条` / `公職選挙法１４条` | `裁判例/最高裁判所大法廷/2026/11/2026-11-11_令和8(行ツ)36_選挙無効請求事件_97268.txt` |
| **日本国憲法13条** (`constitution/1946`, `art-013.md`) | `91846` | `2023-03-09` | `最高裁判所第一小法廷` | `令和4(オ)39` マイナンバー(個人番号)利用差止等請求事件 | `憲法１３条` | `裁判例/最高裁判所第一小法廷/2023/03/2023-03-09_令和4(オ)39_マイナンバー(個人番号)利用差止等請求事件_91846.txt` |
| **会社法429条** (`act/2005/086`, `art-429.md`) | `92441` | `2023-10-23` | `最高裁判所第一小法廷` | `令和3(受)2001` 損害賠償請求事件 | `会社法４２９条１項` | `裁判例/最高裁判所第一小法廷/2023/10/2023-10-23_令和3(受)2001_損害賠償請求事件_92441.txt` |
| **会社法423条** (`act/2005/086`, `art-423.md`) | `90486` | `2021-07-19` | `最高裁判所第二小法廷` | `令和1(受)1968` 損害賠償請求事件 | `会社法４２３条１項` | `裁判例/最高裁判所第二小法廷/2021/07/2021-07-19_令和1(受)1968_損害賠償請求事件_90486.txt` |
| **個人情報保護法17条** (`act/2003/057`, `art-017.md`) | `92777` | `2024-02-21` | `知的財産高等裁判所` | `令和5(ネ)10097` 営業侵害行為差止請求等控訴事件 | `個人情報保護法１７条２項` | `裁判例/知的財産高等裁判所/2024/02/2024-02-21_令和5(ネ)10097_営業侵害行為差止請求等控訴事件_92777.txt` |
| **個人情報保護法2条** (`act/2003/057`, `art-002.md`) | `90230` | `2021-01-19` | `京都地方裁判所` | `平成27(ワ)426` 損害賠償請求事件 | `個人情報保護法２条１項１号` | `裁判例/京都地方裁判所/2021/01/2021-01-19_平成27(ワ)426_損害賠償請求事件_90230.txt` |
| **著作権法19条 (SC RT事件)** (`act/1970/048`, `art-019.md`) | `89597` | `2020-07-21` | `最高裁判所第三小法廷` | `平成30(受)1412` 発信者情報開示請求事件 | `著作権法１９条１項` | `裁判例/最高裁判所第三小法廷/2020/07/2020-07-21_平成30(受)1412_発信者情報開示請求事件_89597.txt` |
| **著作権法112条 + 不競法3条** (`act/1970/048`, `art-112.md`) | `91044` | `2022-03-23` | `知的財産高等裁判所` | `令和3(ネ)10083` 著作権侵害差止等請求控訴事件 | `著作権法１１２条` / `不正競争防止法３条` | `裁判例/知的財産高等裁判所/2022/03/2022-03-23_令和3(ネ)10083_著作権侵害差止等請求控訴事件_91044.txt` |
| **刑法246条の2** (`act/1907/045`, `art-246-2.md`) | `94272` | `2025-07-11` | `最高裁判所第三小法廷` | `令和6(あ)264` 窃盗、電子計算機使用詐欺、覚醒剤取締法違反被告事件 | `刑法２４６条の２` | `裁判例/最高裁判所第三小法廷/2025/07/2025-07-11_令和6(あ)264_窃盗、電子計算機使用詐欺、覚醒剤取締法違反被告事件_94272.txt` |

> **Test Note for `労働基準法39条`**: Notice that Supreme Court cases (`62887`, `52580`) write `労働基準法三九条` (positional kanji without `十`/`第`), while modern District Court cases (`93872`) write `労基法３９条` (abbreviation + full-width Arabic without `第`). Supporting **positional kanji** + **court abbreviation aliases** ensures `GET /api/article/cases?law=act/1947/049&file=art-039.md` returns rich Supreme Court + modern results!
