# `lexifina/japan-law` Repository Ground Truth (`REPO_NOTES.md`)

Ground-truth inspection of the full-history clone at `data/japan-law` for backend and parser development.

---

## 1. Clone State & Performance Setup

- **Location**: `data/japan-law` (full history, 52,481 commits across all refs, 455,607 tracked files on `main`).
- **Branches**:
  - `main` (`origin/main`): `b4469f0c4b0a0aaf4b60d7bb9ce1b40783d3b02d` — currently in-force Japanese laws (`record_to: 2026-12-09`, `checked_on: 2026-12-10`).
  - `mishiko` (`origin/mishiko`, local tracking branch configured): `d4f6c491a30d60b647ceba434814298c181993e7` — promulgated but not-yet-in-force revisions (未施行).
- **Commit-graph Bloom filters generated**: Ran `git commit-graph write --reachable --changed-paths` inside `.git/objects/info/`.
  - Measured latency with commit-graph:
    - `git log -- act/2003/057/art-002.md kojin-joho/art-002.md`: **~0.88s** (down from ~20s)
    - `python3 tools/jiten.py 2018-01-01 act/1947/049 39`: **~0.42s**
    - `git blame act/1947/049/art-039.md`: **~0.56s**
    - Single-pass `git log --no-merges --invert-grep --grep="^Kind: documentation" --name-status main..mishiko`: **~1.12s** (1,632 commits)

---

## 2. Authoritative Catalog & Index Files

### CRITICAL: Use `data/laws.json` + `data/paths.json` for the 1-row-per-law catalog!

- **`laws.csv` has ONE ROW PER REVISION (not one row per law)** — 15 MB, ~50k+ rows.
- **`data/laws.json`** (3.4 MB, **9,004 entries**) is the authoritative **one-object-per-law** metadata file.
- **`data/paths.json`** (578 KB) maps each law's `slug` (from `data/laws.json`) to its current directory path (`law_path`), AND lists old folder names needed for pre-2026-11-10 git history!

#### Exact `data/laws.json` Schema (9,004 entries)

```json
[
  {
    "law_id": "321CONSTITUTION",
    "slug": "kenpo",
    "title": "日本国憲法",
    "num": "昭和二十一年憲法",
    "type": "",
    "baseline": false,
    "first": "1947-05-03",
    "versions": 1,
    "in_force_versions": 1,
    "future_versions": 0,
    "last_in_force": "1947-05-03",
    "files": 105
  },
  {
    "law_id": "415AC0000000057",
    "slug": "kojin-joho",
    "title": "個人情報の保護に関する法律",
    "num": "平成十五年法律第五十七号",
    "type": "法律",
    "baseline": true,
    "first": "2017-03-01",
    "versions": 35,
    "in_force_versions": 30,
    "future_versions": 5,
    "last_in_force": "2026-11-02",
    "files": 211
  }
]
```

**Mapping `data/laws.json` -> `law_path` (CRITICAL GOTCHA)**:
- Use `law_path = paths_json["paths"][entry["slug"]]` (NOT `paths_json["paths"][entry["law_id"]]`!).
  - Reason: The 8 flagship laws use short slugs in `paths.json["paths"]` (`kenpo`, `kojin-joho`, `minpo`, `keiho`, `shoho`, `minji-sosho`, `keiji-sosho`, `kaisha`), while the other 8,996 laws have `slug == law_id`. Using `entry["slug"]` maps **9,004 / 9,004** entries cleanly!
- **5 expired laws** exist in `data/laws.json` & `data/paths.json` whose directories have been deleted from `main` (`Kind: expiry`):
  1. `cabinet-order/2016/216` (`428CO0000000216` 成年後見制度利用促進委員会令)
  2. `ministerial-ordinance/cabinet-office/2016/041` (`428M60000002041` 成年後見制度利用促進委員会事務局組織規則)
  3. `ministerial-ordinance/economy-trade-industry/2022/074` (`504M60000400074`)
  4. `ministerial-ordinance/internal-affairs/2024/046` (`506M60000008046`)
  5. `ministerial-ordinance/internal-affairs/2026/057` (`508M60000008057`)
- Therefore, filtering by `(repo / law_path).is_dir()` yields **8,999 currently active laws on `main`**.

#### Exact `data/paths.json` Format

Top-level keys: `["layout", "since", "note", "kinds", "kind_order", "paths", "issuers", "law_ids"]`.

- `since`: `"2026-11-10"` (date of the layout move commit `963015d858d81f5c3392abe651f434d77f99b703`).
- `kinds` & `kind_order` (all 10 categories):
  1. `constitution`: `"Constitution (憲法)"` — **1** active
  2. `act`: `"Acts (法律)"` — **2,080** active
  3. `cabinet-order`: `"Cabinet Orders (政令)"` — **2,323** active
  4. `imperial-ordinance`: `"Imperial Ordinances (勅令)"` — **69** active
  5. `dajokan-proclamation`: `"Dajōkan proclamations (太政官布告)"` — **6** active
  6. `dajokan-notice`: `"Dajōkan notices (太政官達)"` — **3** active
  7. `ministerial-ordinance`: `"Ministerial Ordinances (府省令)"` — **4,096** active
  8. `rule`: `"Rules of commissions and agencies (規則)"` — **407** active
  9. `regulation`: `"Regulations (規程)"` — **1** active
  10. `pm-decision`: `"Prime Minister decisions (内閣総理大臣決定)"` — **13** active
  - **Total active on `main`**: **8,999** laws.
- `paths`: `dict[old_folder_name, current_law_path]` (9,004 entries).
  - The 8 short-name aliases: `kaisha -> act/2005/086`, `keiho -> act/1907/045`, `keiji-sosho -> act/1948/131`, `kenpo -> constitution/1946`, `kojin-joho -> act/2003/057`, `minji-sosho -> act/1996/109`, `minpo -> act/1896/089`, `shoho -> act/1899/048`.
  - All other keys are e-Gov law IDs (e.g. `"322AC0000000049": "act/1947/049"`).
- `law_ids`: 8 entries mapping short-name slug -> e-Gov `law_id` (`{"kenpo": "321CONSTITUTION", ...}`).
- `issuers`: 803 entries mapping joint-ordinance `law_id` -> list of issuer directory slugs.

#### Exact `laws.csv` Format (Per-Revision Table)

Columns (10):
`act,law_id,law_num,title,promulgated,in_force,stage,files_changed,status,source`

Sample rows:
```csv
act,law_id,law_num,title,promulgated,in_force,stage,files_changed,status,source
日本国憲法,321CONSTITUTION,昭和二十一年憲法,日本国憲法,1946-11-03,1947-05-03,,105,enacted,https://laws.e-gov.go.jp/law/321CONSTITUTION/19470503_000000000000000
個人情報保護法,,(e-Gov baseline),e-Gov の最初の改正履歴（平成二十七年法律第六十五号）,,2017-03-01,,85,baseline,https://laws.e-gov.go.jp/law/415AC0000000057/20170301_427AC0000000065
個人情報保護法,427AC0000000065,平成二十七年法律第六十五号,個人情報の保護に関する法律及び行政手続における特定の個人を識別するための番号の利用等に関する法律の一部を改正する法律,2015-09-09,2017-05-30,2/2,77,in force,https://laws.e-gov.go.jp/law/427AC0000000065
労働基準法,,(e-Gov baseline),e-Gov の最初の改正履歴（平成二十七年法律第三十一号）,,2016-04-01,,178,baseline,https://laws.e-gov.go.jp/law/322AC0000000049/20160401_427AC0000000031
労働基準法,430AC0000000071,平成三十年法律第七十一号,働き方改革を推進するための関係法律の整備に関する法律,2018-07-06,2019-04-01,2/3,15,in force,https://laws.e-gov.go.jp/law/430AC0000000071
```
- Note: `act` is a display name (short name like `個人情報保護法` for some laws, full title for others). `law_id` is the **amending law's** ID (empty for `baseline` rows). `status` is `enacted`, `baseline`, `in force`, or future status.

#### Exact `corpus.json` Structure

Top-level keys:
`["corpus", "name", "acts", "history_from", "built", "dates", "scope", "tool", "in_force_trailer", "record_to", "citation", "label", "language", "checked_on", "history", "record_note"]`

```json
{
  "corpus": "jp/national/acts",
  "name": "Japanese law: 9004 laws and regulations in force from e-Gov 法令検索 ...",
  "acts": [
    "昭和二十一年憲法",
    "平成十五年法律第五十七号",
    "明治二十九年法律第八十九号",
    ... // 9,004 law numbers
  ],
  "history_from": "1872-11-09",
  "built": "2026-12-10",
  "dates": { "commit": "in-force", "other_trailers": ["Promulgated"], "time": "12:00 Asia/Tokyo (UTC+9, no summer time)" },
  "tool": "tools/jiten.py",
  "in_force_trailer": "In-force",
  "record_to": "2026-12-09",
  "citation": {
    "file": "([0-9A-Za-z-]+)/art-0*([0-9]+(?:-[0-9]+)*)\\.md",
    "cites": "第{n}",
    "numerals": "ja",
    "not_followed_by": "[のノ][一二三四五六七八九十]",
    "not_preceded_by": "[法令則）]"
  },
  "label": "Japan",
  "language": "ja",
  "checked_on": "2026-12-10",
  "history": "in-force"
}
```

#### Exact `ACTS.md` Format (First 30 Lines)

Markdown tables grouped by `## <Kind> (<Japanese>) (<count>)`:
```markdown
# Every law in this repository

9004 laws; 5 of them have since ended and their folders are gone from the tip ...

## The Constitution and the codes, by name
| Law | Number | Folder |
| --- | --- | --- |
| 民法 | 明治二十九年法律第八十九号 | [`act/1896/089/`](act/1896/089/) |
...
## Constitution (憲法) (1)
| Law | Number | Folder | Versions | Latest in force |
| --- | --- | --- | ---: | --- |
| 日本国憲法 | 昭和二十一年憲法 | [`constitution/1946/`](constitution/1946/) | 1 | 1947-05-03 |

## Acts (法律) (2080)
| Law | Number | Folder | Versions | Latest in force |
| --- | --- | --- | ---: | --- |
| 明治二十二年法律第三十四号（決闘罪ニ関スル件） | 明治二十二年法律第三十四号 | [`act/1889/034/`](act/1889/034/) | 3 | 2025-06-01 |
```

#### Exact `data/day-laws.csv` Format (16.6 MB)

Fallback table mapping pre-2026-12-10 commit SHAs (before `Amending-law:` trailers were added) to all amending laws taking effect on that day:

Columns (12):
`commit,branch,kind,in_force,act,revision,author,position,laws_that_day,merged_laws,day_laws,day_revisions`

Sample rows:
```csv
commit,branch,kind,in_force,act,revision,author,position,laws_that_day,merged_laws,day_laws,day_revisions
166740fdb0ac13de6a85d49bf85781dd6b4cf340,main,baseline,1872-11-09,dajokan-proclamation/1872/337,105DF0000000337_18721109_000000000000000,e-gov,1,1,105DF0000000337 (enacted),105DF0000000337 (enacted),105DF0000000337_18721109_000000000000000
f7b61260aa328e8ef7f64fdca5f3ce34e79868f9,main,correction,2022-06-17,act/1889/034,122AC0000000034_20220617_504AC0000000068,504AC0000000068,1,1,504AC0000000068 令和四年法律第六十八号,504AC0000000068 令和四年法律第六十八号,122AC0000000034_20220617_504AC0000000068
```
- `day_laws` and `day_revisions` are `; `-delimited when multiple amending laws took effect on the same day.

---

## 3. Directory Hierarchy & Path Depths (CRITICAL!)

Law directories vary from **depth 2 to depth 5** — do NOT assume fixed 3-segment paths!

| Kind | Depth | Pattern | Real Examples |
|---|---:|---|---|
| `constitution` | 2 | `constitution/<year>` | `constitution/1946` |
| `act` | 3 | `act/<year>/<number>` | `act/1947/049`, `act/1896/089` |
| `cabinet-order` | 3 | `cabinet-order/<year>/<number>` | `cabinet-order/1947/001` |
| `imperial-ordinance` | 3 | `imperial-ordinance/<year>/<number>` | `imperial-ordinance/1886/051`, `imperial-ordinance/1886/unnumbered-0` |
| `dajokan-proclamation` | 3 | `dajokan-proclamation/<year>/<number>` | `dajokan-proclamation/1872/337` |
| `dajokan-notice` | 3 | `dajokan-notice/<year>/<number>` | `dajokan-notice/1875/152` |
| `pm-decision` | 3 | `pm-decision/<year>/<mmdd[-n]>` | `pm-decision/1976/1223`, `pm-decision/2000/0821-1` |
| `regulation` | 4 | `regulation/<issuer>/<year>/<number>` | `regulation/national-public-safety-commission/1954/002` |
| `ministerial-ordinance` (single issuer) | 4 | `ministerial-ordinance/<issuer>/<year>/<number>` | `ministerial-ordinance/agriculture-commerce/1906/027` (41 issuer subdirs) |
| `ministerial-ordinance` (joint) | **5** | `ministerial-ordinance/joint/<issuers>/<year>/<number>` | `ministerial-ordinance/joint/cao-digital-mof-mhlw-maff-meti/2024/001` |
| `rule` (single issuer) | 4 | `rule/<issuer>/<year>/<number>` | `rule/board-of-audit/1947/001` (24 issuer subdirs) |
| `rule` (joint) | **5** | `rule/joint/<issuers>/<year>/<number>` | `rule/joint/cao-jftc-ppc-mic-moj-mof-mext-mhlw-maff-meti-mlit-moe-nra/2021/002` |

**Tip for parsing `year` and `number` from `law_path`**:
- If `kind == "constitution"`: `year = parts[1]` (`"1946"`), `number = ""`.
- For all others: `year = parts[-2]`, `number = parts[-1]` (works for depths 3, 4, AND 5!).
- For splitting a git diff file path into `(law_path, rel_file)`: check candidate prefixes of length 5, 4, 3, 2 against the `set(paths_json["paths"].values())` lookup set!

---

## 4. Files Inside a Law Directory & Filename Conventions

### Complete File Inventory of `act/1947/049/` (労働基準法 — 189 files total)
- `README.md` — **Pre-built ordered table of every provision** (`| 規定 | ファイル | 改正回数 | 最終改正 |`), including exact Japanese titles for every `art-*`, `suppl/*`, and `appdx/*` file!
- `title.md` — Law number (line 1) + `# 労働基準法` (line 3)
- `toc.md` — `# 労働基準法目次` followed by `- 第一章　総則`, ..., `- 附則`
- **124 `art-*.md` files**: `art-001.md` .. `art-121.md`, including:
  - Branch articles: `art-032-2.md`, `art-032-3.md`, `art-032-3-2.md`, `art-032-4.md`, `art-032-4-2.md`, `art-032-5.md`, `art-038-2.md`, `art-038-3.md`, `art-038-4.md`, `art-041-2.md`, `art-064-2.md`, `art-064-3.md`, `art-096-2.md`, `art-096-3.md`, `art-104-2.md`, `art-105-2.md`, `art-115-2.md`
  - Deleted range files: `art-029-to-031.md`, `art-043-to-055.md`
- **59 `suppl/*.md` files**: `suppl/original.md`, `suppl/s22-97.md` .. `suppl/s62-99.md`, `suppl/h3-76.md` .. `suppl/h30-71.md`, `suppl/r2-13.md` .. `suppl/r8-60.md`
- **3 `appdx/*.md` files**: `appdx/table-1.md`, `appdx/table-2.md`, `appdx/table-3.md`

### Non-`art-*.md` Files Across All 8,999 Laws
| File / Dir | Count | Notes |
|---|---:|---|
| `title.md` | 8,999 | Line 1: law number; Line 3: `# <Law Title>` |
| `README.md` | 8,999 | Per-law summary + ordered provision table (`規定`, `ファイル`, `改正回数`, `最終改正`) |
| `suppl/` | 8,947 | Supplementary provisions: `original.md`, `<era><yr>-<num>.md` (e.g. `h30-71.md`), or `<era><yr>-<mmdd>-<kind><num>.md` (e.g. `r6-0731-m108.md`) |
| `enact.md` | 6,838 | Enacting formula (制定文) |
| `appdx/` | 2,545 | Appendices: `table-1.md`, `table-1-2.md`, `style-1.md`, `note-1.md`, `fig-1.md`, `format-1.md`, `appdx-1.md`, `tablex-1.md` |
| `toc.md` | 2,241 | Law Table of Contents (`# <Title>目次` + `- 第一章　...`) |
| `main.md` | 1,202 | Main body for laws WITHOUT numbered articles (only paragraphs `１　...`, `２　...`)! **Important**: When building TOC/default article, laws without `art-*.md` use `main.md`! |
| `order.txt` | 153 | Explicit file order override (one relative path per line) when official text differs from default order |
| `main-appdx/` | 74 | Appendices printed before supplementary provisions |
| `preamble.md` | 54 | Preamble (前文), e.g., `constitution/1946/preamble.md` |
| `joyu.md` | 1 | `constitution/1946/joyu.md` (`# 上諭`) |

### Article Filename Zero-Padding & Naming Rules (for `@parser`)
Confirmed from `tools/jiten.py` (`file_for()`) and actual `act/1896/089/` (民法, 1,173 files) & `act/1947/049/`:
- **Main article number**: zero-padded to **at least 3 digits** (`f'art-{num:03d}'`):
  - `1` -> `art-001.md`
  - `39` -> `art-039.md`
  - `709` -> `art-709.md`
  - `1000` -> `art-1000.md` (4 digits, NO extra padding; confirmed in `act/1896/089/art-1000.md`..`art-1050.md`)
- **Branch numbers (`の二`, `の三の二`)**: **NOT zero-padded**, joined with `-`:
  - `第三十二条の二` -> `art-032-2.md`
  - `第三十二条の三の二` -> `art-032-3-2.md`
- **Deleted range files**: `art-029-to-031.md` (`第二十九条から第三十一条まで　削除`).
  - Note: If a reference cites `第三十条` and `art-030.md` doesn't exist, checking range files (`art-029-to-031.md`) can even resolve deleted articles!
- **Ordering**: Alphabetical string sort puts `art-032-2.md` BEFORE `art-032.md`! Always sort using `tools/jiten.py`'s `_place()` tuple logic (or `order.txt` / `README.md` order) so `art-032.md` precedes `art-032-2.md`, `art-032-3.md`, `art-032-3-2.md`.

---

## 5. Exact Markdown Format of Articles (CRITICAL for `@parser`!)

Every physical block is a **single line** separated by **blank lines** (`\n\n`). This guarantees 1-to-1 correspondence between physical line numbers (`line_no`) and `git blame` lines!

### Key Format Rules Verified Across Real Articles

1. **Structural Headings (`編・章・節・款・目`)**:
   - Appear at the top of the **first article in that division**, ALWAYS using `## ` (H2):
     - `act/1896/089/art-001.md`:
       - L1: `## 第一編　総則`
       - L3: `## 第一章　通則`
       - L5: `（基本原則）`
       - L7: `第一条　私権は、公共の福祉に適合しなければならない。`
     - `act/1896/089/art-709.md`:
       - L1: `## 第五章　不法行為`
       - L3: `（不法行為による損害賠償）`
       - L5: `第七百九条　故意又は過失によって...`
     - `constitution/1946/art-009.md`:
       - L1: `## 第二章　戦争の放棄`
       - L3: `第九条　日本国民は、...`
   - `suppl/*.md` and `appdx/*.md` use `# ` (H1):
     - `suppl/h30-71.md` L1: `# 附　則　（平成三〇年七月六日法律第七一号）`
     - `appdx/table-1.md` L1: `# 別表第一（第三十三条、第四十条、第四十一条、第五十六条、第六十一条関係）`
2. **Article Captions (`見出し`)**:
   - Standalone line wrapped in full-width parentheses `（...）` right before the `第〇条　...` line: e.g., `（年次有給休暇）`, `（定義）`, `（不法行為による損害賠償）`.
   - **Optional!** Some articles have NO caption at all (e.g., `act/1947/049/art-010.md` starts on L1 with `第十条　この法律で使用者とは、...`; `act/1947/049/art-038-4.md` starts on L1 with `第三十八条の四　...`; `constitution/1946/art-009.md` has no caption).
3. **Paragraphs (`項`) — TWO DISTINCT STYLES (CRITICAL!)**:
   - **Paragraph 1**: Starts with `第<Kanji>条[の<Kanji>]*　` (full-width space `\u3000` after article number), e.g., `第三十九条　使用者は...` or `第二条　この法律において...`. (Exception: `main.md` in article-less laws starts with `１　...`!)
   - **Paragraph 2+ — Modern Style** (e.g. `act/2003/057/art-002.md`, `act/1896/089/art-001.md`):
     - Prefixed with **full-width Arabic digits** + full-width space: `２　...`, `３　...`, ..., `１０　...`, `１１　...`.
   - **Paragraph 2+ — Older Unnumbered Style** (e.g. `act/1947/049/art-039.md`, `art-001.md`, `art-038-4.md`, `constitution/1946/art-009.md`):
     - **NO leading `２　`, `３　` number!** Subsequent paragraphs are plain text lines starting directly with prose (e.g. `art-039.md` L5: `使用者は、一年六箇月以上...` is **Paragraph 2**; L21: `次に掲げる労働者...` is **Paragraph 3**; L27 is **Paragraph 4**; L35 is **Paragraph 5**; L37 is **Paragraph 6**; L39 is **Paragraph 7**; L41 is **Paragraph 8**; L43 is **Paragraph 9**; L45 is **Paragraph 10**!).
     - Therefore `@parser` MUST track an incrementing `para_counter` (incrementing on every non-heading, non-caption, non-item, non-table, non-blank prose line; resetting/syncing if an explicit full-width digit `２`..`９９` prefix is present, and starting at 1 on the `第〇条　` line)!
4. **Items (`号`) & Nested Subitems (`イロハ`, `（１）`)**:
   - Level 1 (`号`, `indent_level=1`, `kind="item"`): `- 一　...`, `- 二　...`, ..., `- 十五　...` (0 leading spaces, `- ` followed by Kanji numeral + `\u3000`).
   - Level 2 (`イ・ロ・ハ`, `indent_level=2`, `kind="subitem"`): `  - イ　...`, `  - ロ　...`, `  - ハ　...` (**2 leading spaces** + `- ` + katakana + `\u3000`; verified in `act/2003/057/art-078.md`).
   - Level 3 (`（１）・（２）`, `indent_level=3`, `kind="subitem"`): `    - （１）　...`, `    - （２）　...` (**4 leading spaces** + `- ` + full-width parenthesized digits + `\u3000`; verified in `act/2005/086/art-937.md`).
5. **Inline Tables (e.g. `act/1947/049/art-039.md` L7–L19)**:
   - Pipe-delimited rows separated by blank lines, **with NO `| --- | --- |` header separator row**:
     ```markdown
     | 六箇月経過日から起算した継続勤務年数 | 労働日 |

     | 一年 | 一労働日 |

     | 六年以上 | 十労働日 |
     ```
   - **Important for paragraph numbering**: Table lines (`line.startswith("|")`) belong to the preceding paragraph (in `art-039.md`, L7–L19 are part of Paragraph 2) — do NOT increment `para_num` for table lines!
6. **Definition Patterns Observed in Real Samples**:
   - Quoted statutory: `act/1947/049/art-009.md`: `この法律で「労働者」とは、...をいう。`
   - **Unquoted** statutory: `act/1947/049/art-010.md`: `この法律で使用者とは、...をいう。` (NO `「」`!)
   - Modern statutory (`において`): `act/2003/057/art-002.md`: `この法律において「個人情報」とは、...をいう。` / `この法律において個人情報について「本人」とは、...`
   - Parenthetical / Scoped abbreviations:
     - `（以下「六箇月経過日」という。）` (`art-039.md` L5)
     - `（第一号において「通常の労働者の週所定労働日数」という。）` (`art-039.md` L21)
     - `（以下この条において「対象業務」という。）` (`art-038-4.md` L3)
     - `（第百六条第一項を除き、以下「決議」という。）` (`art-038-4.md` L29)
     - `（以下この号において「法人等」という。）` (`act/2003/057/art-078.md` L15)
     - `（以下この節において「開示決定等」という。）` (`act/2003/057/art-078.md` L21)
     - Cross-law alias in `suppl/h30-71.md`: `改正後の労働基準法（以下「新労基法」という。）`
     - Cross-law alias in `cabinet-order/2003/370/main.md`: `独立行政法人日本芸術文化振興会法（以下「法」という。）`
   - Deeply nested parentheses (3–4 levels!): `act/2003/057/art-002.md` L5 has `（文書、図画若しくは電磁的記録（電磁的方式（電子的方式、磁気的方式その他人の知覚によっては認識することができない方式をいう。次項第二号において同じ。）で作られる記録をいう。以下同じ。）に記載され、...（個人識別符号を除く。）をいう。以下同じ。）` — depth 1, 2, AND 3!
7. **Cross-Law Reference Patterns Observed in Real Samples**:
   - With law number: `健康保険法（大正十一年法律第七十号）第四十条第一項` (`art-039.md` L43)
   - Without law number (full title): `育児休業、介護休業等育児又は家族介護を行う労働者の福祉に関する法律第二条第一号` (`art-039.md` L45 — notice the comma `、` inside the law title!)
   - With `同条`: `...法律第二条第一号に規定する育児休業又は同条第二号に規定する介護休業` (`art-039.md` L45 — `同条` refers back to the OTHER law's `第二条`, NOT the current law!)
   - With `同法`: `国家行政組織法第八条の二の施設等機関及び同法第八条の三の特別の機関` (`act/2003/057/art-002.md` L47)
   - Combined ranges/conjunctions: `第一項から第三項まで`, `第五項又は第六項`, `前二項`, `前三項`, `前各項`, `前項`, `次項`, `前条第一項`, `次条第四項、第六項及び第九項ただし書` (`art-038-4.md` L29).

---

## 6. Exact Workings of `tools/jiten.py` (Time-Travel `In-force:` Resolution)

Read in full (198 lines, stdlib only). Backend can replicate its exact logic in Python with `subprocess.run(['git', ...])` and LRU caching:

1. **Branch selection (`commit_on(day, act)`)**:
   - `future = day > dt.date.today().isoformat() and git('branch', '--list', 'mishiko').strip()`
   - `branch = 'mishiko' if future else 'main'`
2. **Historical folder resolution (`folders_of(act)`)**:
   - Reads `data/paths.json['paths']` (old folder -> new folder).
   - For a current `law_path` (e.g. `act/1947/049`), passes BOTH current AND old folder names (`['act/1947/049', '322AC0000000049']`, or `['act/2003/057', 'kojin-joho']`) to `git log`!
3. **`In-force:` Commit Selection (CRITICAL — NEVER use `git log --before`!)**:
   - Git commit dates cannot represent pre-1970 dates accurately AND back-filled `Kind: correction` commits appear AFTER the newer `Kind: baseline` commit in topological order!
   - Instead, `jiten.py` runs:
     ```
     git log --format=%H%x09%(trailers:key=In-force,valueonly,separator=)%x09%(trailers:key=Kind,valueonly,separator=) <branch> -- <current_path> <old_path>
     ```
   - Iterates output lines (newest commit to oldest commit):
     - Skips any commit where `kind.strip() == 'documentation'`.
     - Returns the **first commit** where `in_force` is non-empty and `in_force <= day`!
   - **Important nuance for `Kind: correction` laws** (like `act/1947/049`):
     - Topological order on `main` for `act/1947/049/art-039.md` is:
       1. `963015d8` (`Kind: documentation`, layout move) — skipped
       2. `e321b4f6` (`Kind: correction`, `In-force: 2019-04-01`, `平成三十年法律第七十一号`)
       3. `a6e0d14a` (`Kind: correction`, `In-force: 2016-04-01`, `e-Gov`)
       4. `69260c07` (`Kind: baseline`, `In-force: 2026-07-17`, `e-Gov`)
     - Notice! Because `e321b4f6` (`2019-04-01`) and `a6e0d14a` (`2016-04-01`) were appended as `Kind: correction` AFTER `69260c07` (`2026-07-17`), and then a final restoration commit returned `act/1947/049` (other files) to `2026-07-17`:
       - When querying `day = 2018-01-01` for law folder `act/1947/049`: the restoration commit (`2026-07-17`) is > `2018-01-01`, `2019-04-01` is > `2018-01-01`, and the first commit `<= 2018-01-01` is the 2017-06-02 / 2016-04-01 commit — verified: `tools/jiten.py 2018-01-01 act/1947/049 39` returns **41 lines** (pre-働き方改革, missing the 2019 5-day paid leave mandate lines 39–42 of the current 45-line file)!
       - When resolving `act` folder name at that historical `commit`: check `git cat-file -e <commit>:<name>` across `[current_path, old_path]` (`at()` function) because commits before `2026-11-10` store the file at `<old_path>/<file>` (e.g. `322AC0000000049/art-039.md`), NOT `act/1947/049/art-039.md`!
       - **CRITICAL FOR `GET /api/article?date=...` & `GET /api/article/diff`**: Always use `at(commit, [law_path, *old_paths])` before calling `git show <commit>:<resolved_folder>/<file>`!
4. **Provision Ordering (`order()` & `official_order()`)**:
   - Checks `<law_path>/order.txt` first (153 laws have one); otherwise sorts by `_place()`:
     - `(0,)` `title`, `(0, 1)` `enact`, `(1,)` `toc`, `(2,)` `preamble`, `(3, 0)` `main`, `(3, num, *branches)` `art-*`, `(3, 10**6, ...)` `main-appdx/*`, `(4, ...)` `suppl/*` (`original` first, then chronological by era `mtshr` + year + num), `(5, ...)` `appdx/*` (`table`, `note`, `style`, `appdx`, `fig`, `format`, `tablex`).
5. **Multiple Amending Laws on One Day (`laws()`)**:
   - First checks `Amending-law:` trailers on the commit (present from 2026-12-10 onward).
   - If empty, falls back to `data/day-laws.csv` matching `row['commit'] == commit_sha`.

---

## 7. Exact Commit Message & Trailer Formats (`main` & `mishiko`)

### Observed Trailer Keys
- **`main`** (recent 3,000 commits): `In-force`, `Promulgated`, `Kind`, `Revision`, `Previous-revision`, `Amending-law`, `Stage`, `Corrects`, `Supersedes`, `Reason`, `Act-path`, `Affecting`, `Version-act`, `Label`, `Evidence`, `Repeal-status`, `Source`, `Consolidated`, `Files`, `Moved`, `Paths`.
  - Observed `Kind:` values: `baseline`, `correction`, `documentation`, `expiry`, `constitution` (note: regular chronological amendment commits often have **no** `Kind:` trailer at all!).
- **`mishiko`** (`main..mishiko`, 1,632 non-doc commits): `In-force`, `Promulgated`, `Date-note`, `Stage`, `Amending-law`, `Affecting`, `Evidence`, `Revision`, `Previous-revision`, `Source`, `Consolidated`, `Kind` (39 `documentation`/merge commits).

### Real Commit Examples

1. **Chronological Amendment (with `Amending-law:` and `Stage:`)**:
   ```
   Author: 令和五年厚生労働省令第百七号 (Ministerial Ordinance No. 100107 of 2023) <505M60000100107@e-gov.invalid>
   Subject: 厚生労働省組織規則: 第七百十条の二の二（令和五年厚生労働省令第百七号）
   Promulgated: 2023-08-30 (令和五年厚生労働省令第百七号)
   In-force: 2024-01-01
   Stage: 2 of 2
   Amending-law: 505M60000100107 令和五年厚生労働省令第百七号 413M60000100001_20240101_505M60000100107
   Amending-law: 505M60000100159 令和五年厚生労働省令第百五十九号 413M60000100001_20240101_505M60000100159
   Revision: 413M60000100001_20240101_505M60000100107
   ```
   - Note: `Promulgated:` format is `"YYYY-MM-DD (法律番号)"` — parse date via leading 10 chars (`YYYY-MM-DD`) and optionally extract the amending law name from parentheses!
   - Note: `Amending-law:` can appear **multiple times** in one commit, formatted `"<law_id> <Japanese law_num> <revision_id>"`.

2. **Back-filled Correction Commit (on `act/1947/049/art-039.md`)**:
   ```
   SHA: e321b4f6c7f3165d772a2f054138f1dd3f664b8b
   Author: 平成三十年法律第七十一号 (Act No. 71 of 2018) <430AC0000000071@e-gov.invalid>
   Subject: 労働基準法: 2019-04-01 施行の版（改正履歴から補完）
   Kind: correction
   In-force: 2019-04-01
   Corrects: 322AC0000000049 2019-04-01..2020-03-31
   Supersedes: none
   Reason: earlier version back-filled from e-Gov revision history
   Act-path: 322AC0000000049
   Promulgated: 2018-07-06 (平成三十年法律第七十一号)
   Stage: 2 of 3
   Revision: 322AC0000000049_20190401_430AC0000000071
   ```

3. **Baseline Commit (`is_initial_egov = True`)**:
   ```
   SHA: 69260c076f50d6298b447be6e5381ef210b85079
   Author: e-Gov 法令検索 (デジタル庁) <e-gov@e-gov.invalid>
   Kind: baseline
   Label: oldest version available
   Promulgated: 1947-04-07 (昭和二十二年法律第四十九号)
   In-force: 2026-07-17
   Version-act: 令和八年法律第六十号
   Revision: 322AC0000000049_20260717_508AC0000000060
   ```
   - **Detecting `is_initial_egov`**: `author.startswith("e-Gov")` OR `email == "e-gov@e-gov.invalid"` OR `Kind == "baseline"`.
   - **Verified `git blame act/1947/049/art-039.md`**:
     - Lines 1–38 & 43–45 -> `69260c07` (`e-Gov 法令検索 (デジタル庁)`, `In-force: 2026-07-17`, `Kind: baseline`)
     - Lines 39–42 -> `e321b4f6` (`平成三十年法律第七十一号 (Act No. 71 of 2018)`, `In-force: 2019-04-01`, `Promulgated: 2018-07-06`, `Stage: 2 of 3`) — the 2019 働き方改革 5-day paid leave mandate!

4. **Mishiko Commit (with `Date-note:`)**:
   ```
   SHA: f12bf4a5e40a03622eb3c63d8c7bce92546616c4
   Author: 令和八年法律第五十六号 (Act No. 56 of 2026) <508AC0000000056@e-gov.invalid>
   Subject: 個人情報保護法: 84件の規定（令和八年法律第五十六号）
   Promulgated: 2026-07-17 (令和八年法律第五十六号)
   In-force: 2028-07-16
   Date-note: scheduled day, not yet fixed (公布の日から起算して二年を超えない範囲内において政令で定める日)
   Stage: 3 of 3
   Amending-law: 508AC0000000056 令和八年法律第五十六号 415AC0000000057_20280716_508AC0000000056
   ```

5. **Pre-2026-12-10 Commits Missing `Amending-law:`**:
   - Many older commits on `main` and `mishiko` do NOT have `Amending-law:` trailers.
   - Reliable fallback order for `amending_law` / `amending_laws`:
     1. `Amending-law:` trailer(s) (extract the Japanese law number token, e.g. `令和八年法律第五十六号`)
     2. `data/day-laws.csv` lookup by commit SHA (optional fast index)
     3. `Author` name (strip English suffix `" (Act No. ...)"` if not `e-Gov`) or parenthetical in `Promulgated: YYYY-MM-DD (<law_num>)`!

6. **History Query Tip (`GET /api/article/history`)**:
   - Pass BOTH current and old file paths (`git log --invert-grep --grep="^Kind: documentation" -- <law_path>/<file> <old_folder>/<file>`) — it is faster and more reliable than `--follow` across multi-commit renames, and deduplicates cleanly.
   - Always sort final revisions by `in_force` descending (because `Kind: correction` commits appear out of chronological order in git topology!).

---

## 8. `main..mishiko` Exact Diff Counts & Sample Articles

### Exact `git diff --name-status main..mishiko` Counts
- **Total changed entries**: **9,666**
  - Status breakdown: `M` (modified): **6,958**, `A` (added): **2,457**, `D` (deleted): **246**, `R` (renamed): **5**
  - Non-law top-level files: **2** (`vulnerabilities/tools/run.sh`, `vulnerabilities/tools/run_triage.sh`) — filter these out!
- **Total laws with `mishiko` changes**: **707** laws (all 707 exist in `data/paths.json`)
  - Laws with at least one `art-*.md` change: **651**
- **Total changed non-README `.md` files inside laws**: **9,641**
- **Total changed `art-*.md` files**: **7,668**

### CRITICAL GOTCHA for `mishiko` Metadata Lookup!
On 2026-11-10, `main`'s layout move was merged into `mishiko` as commit `20c38ede7d2834d9751f7f5798407ae64d2f72d9` (`Kind: documentation`, `"Layout: main's folder move, merged into mishiko"`).
- **DO NOT** run `git log -1 main..mishiko -- <law_path>/<file>` — for any `mishiko` commit authored before 2026-11-10, that hits `20c38ede` (`Kind: documentation`) with NO `In-force:` or `Amending-law:`!
- **RECOMMENDED FAST STRATEGY (~1.12s total, cache once in memory at startup / first call!)**:
  Run a single pass:
  ```
  git log --no-merges --invert-grep --grep="^Kind: documentation" --name-status \
    --format="COMMIT%x1f%H%x1f%an%x1f%s%x1f%(trailers:key=In-force,valueonly,separator=)%x1f%(trailers:key=Promulgated,valueonly,separator=)%x1f%(trailers:key=Date-note,valueonly,separator=)%x1f%(trailers:key=Amending-law,valueonly,separator=;)%x1f%(trailers:key=Stage,valueonly,separator=)" \
    main..mishiko
  ```
  - Normalize every touched file's prefix through `paths_json["paths"]` (converting pre-move `minpo/art-007.md` -> `act/1896/089/art-007.md` and `322AC0000000049/art-057.md` -> `act/1947/049/art-057.md`), then join with `git diff --name-status main..mishiko`!
  - In **1.12 seconds**, this builds the complete, 100% accurate `(law_path, file) -> mishiko commit metadata` map for all 707 laws and 9,641 files!
  - Meanwhile, reading the actual `mishiko` file content ALWAYS works directly at the new path via `git show mishiko:<law_path>/<file>` (because `mishiko` tip already has the new layout!).

### 7 Real Interesting `mishiko` Articles (Verified)

| Law | Path & File | Status | Scheduled `In-force:` | `Promulgated:` | Amending Law | `Date-note:` | Commit SHA |
|---|---|---|---|---|---|---|---|
| 個人情報の保護に関する法律 | `act/2003/057/art-002.md` | `M` | `2028-07-16` | `2026-07-17` | 令和八年法律第五十六号 (`Stage: 3 of 3`) | `scheduled day, not yet fixed (公布の日から起算して二年を超えない範囲内において政令で定める日)` | `f12bf4a5e40a` |
| 民法 | `act/1896/089/art-007.md` | `M` | `2028-12-23` | `2026-06-24` | 令和八年法律第四十五号 (`Stage: 3 of 4`) | `scheduled day, not yet fixed (公布の日から起算して二年六月を超えない範囲内において政令で定める日)` | `f1f295438430` |
| 労働基準法 | `act/1947/049/art-057.md` | `M` | `2028-12-23` | `2026-06-24` | 令和八年法律第四十六号 (`Stage: 2 of 2`) | `scheduled day, not yet fixed (民法等の一部を改正する法律（令和八年法律第四十五号）の施行の日)` | `ac7567795423` |
| 会社法 | `act/2005/086/art-331.md` | `M` | `2027-07-22` | `2026-07-23` | 令和八年法律第六十四号 (`Stage: 4 of 4`) | `scheduled day, not yet fixed (公布の日から起算して一年を超えない範囲内において政令で定める日)` | `0e0529256718` |
| 著作権法 | `act/1970/048/art-004-2.md` | `M` | `2029-06-23` | `2026-06-24` | 令和八年法律第四十八号 (`Stage: 2 of 2`) | `scheduled day, not yet fixed (公布の日から起算して三年を超えない範囲内において政令で定める日)` | `67c82897521a` |
| 刑事訴訟法 | `act/1948/131/art-020.md` | `M` | `2028-12-23` | `2026-06-24` | 令和八年法律第四十六号 (`Stage: 2 of 2`) | `scheduled day, not yet fixed (民法等の一部を改正する法律（令和八年法律第四十五号）の施行の日)` | `7016a2d0b4cf` |
| 商法 | `act/1899/048/art-006.md` | `M` | `2028-12-23` | `2026-06-24` | 令和八年法律第四十六号 (`Stage: 2 of 2`) | `scheduled day, not yet fixed (民法等の一部を改正する法律（令和八年法律第四十五号）の施行の日)` | `a60b0d3451d1` |

---

## 9. Exact Metadata for the 20 Featured Laws (`GET /api/laws?featured=true`)

Match by `law_path` directly (note that 独占禁止法's official title in `laws.json` starts with `昭和二十二年法律第五十四号（...）`!):

| # | Common Name | `law_path` | Official `title` in `data/laws.json` | `num` | `slug` | `versions` (`future`) | `last_in_force` |
|---:|---|---|---|---|---|---:|---|
| 1 | 日本国憲法 | `constitution/1946` | 日本国憲法 | 昭和二十一年憲法 | `kenpo` | 1 (0) | `1947-05-03` |
| 2 | 民法 | `act/1896/089` | 民法 | 明治二十九年法律第八十九号 | `minpo` | 37 (5) | `2026-06-24` |
| 3 | 刑法 | `act/1907/045` | 刑法 | 明治四十年法律第四十五号 | `keiho` | 16 (0) | `2026-05-21` |
| 4 | 商法 | `act/1899/048` | 商法 | 明治三十二年法律第四十八号 | `shoho` | 9 (2) | `2026-12-02` |
| 5 | 会社法 | `act/2005/086` | 会社法 | 平成十七年法律第八十六号 | `kaisha` | 32 (5) | `2026-08-12` |
| 6 | 民事訴訟法 | `act/1996/109` | 民事訴訟法 | 平成八年法律第百九号 | `minji-sosho` | 18 (1) | `2026-06-24` |
| 7 | 刑事訴訟法 | `act/1948/131` | 刑事訴訟法 | 昭和二十三年法律第百三十一号 | `keiji-sosho` | 35 (4) | `2026-10-20` |
| 8 | 労働基準法 | `act/1947/049` | 労働基準法 | 昭和二十二年法律第四十九号 | `322AC0000000049` | 15 (2) | `2026-07-17` |
| 9 | 労働契約法 | `act/2007/128` | 労働契約法 | 平成十九年法律第百二十八号 | `419AC0000000128` | 4 (0) | `2020-04-01` |
| 10 | 個人情報保護法 | `act/2003/057` | 個人情報の保護に関する法律 | 平成十五年法律第五十七号 | `kojin-joho` | 35 (5) | `2026-11-02` |
| 11 | 著作権法 | `act/1970/048` | 著作権法 | 昭和四十五年法律第四十八号 | `345AC0000000048` | 40 (3) | `2026-06-24` |
| 12 | 行政手続法 | `act/1993/088` | 行政手続法 | 平成五年法律第八十八号 | `405AC0000000088` | 11 (1) | `2026-07-24` |
| 13 | 独占禁止法 | `act/1947/054` | 昭和二十二年法律第五十四号（私的独占の禁止及び公正取引の確保に関する法律） | 昭和二十二年法律第五十四号 | `322AC0000000054` | 22 (1) | `2026-05-21` |
| 14 | 金融商品取引法 | `act/1948/025` | 金融商品取引法 | 昭和二十三年法律第二十五号 | `323AC0000000025` | 61 (7) | `2026-11-30` |
| 15 | 借地借家法 | `act/1991/090` | 借地借家法 | 平成三年法律第九十号 | `403AC0000000090` | 10 (1) | `2026-05-21` |
| 16 | 特定商取引法 | `act/1976/057` | 特定商取引に関する法律 | 昭和五十一年法律第五十七号 | `351AC0000000057` | 22 (1) | `2026-08-12` |
| 17 | 消費税法 | `act/1988/108` | 消費税法 | 昭和六十三年法律第百八号 | `363AC0000000108` | 65 (7) | `2026-11-01` |
| 18 | 所得税法 | `act/1965/033` | 所得税法 | 昭和四十年法律第三十三号 | `340AC0000000033` | 84 (10) | `2026-12-01` |
| 19 | 法人税法 | `act/1965/034` | 法人税法 | 昭和四十年法律第三十四号 | `340AC0000000034` | 69 (6) | `2026-10-01` |
| 20 | 道路交通法 | `act/1960/105` | 道路交通法 | 昭和三十五年法律第百五号 | `335AC0000000105` | 33 (0) | `2026-07-21` |
