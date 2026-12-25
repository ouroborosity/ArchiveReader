---
name: triage-catalog-reports
description: Aggregate and diagnose catalog misclassification reports from GitHub Issues (`catalog-sorting`) and local `data/sorting-reports.jsonl`, identify systemic root causes across `catalog-staging.db`, propose generalized sorting rule fixes in `packs.toml`/`subpacks.toml`/`classify.rs`, verify collateral impact with `classify-diff`, and lock fixes into `classification_golden.toml`. Use whenever the user asks to check, review, or triage catalog sorting reports.
---

# Triage Catalog Sorting Reports

Follow this protocol whenever the user asks to check, review, or fix reported catalog misclassifications.

## 1. Aggregate All Open Reports

Collect reports from both sources and merge them into a single JSON file in scratch (e.g., `reports-batch.json` containing an array of `{ seriesId, seriesName, reportedFromPack, suggestedPack, note }`):

1. **GitHub Issues (community & synced reports):**
   Fetch open issues labeled `catalog-sorting` from `ouroborosity/ArchiveReader`:
   - If `gh` CLI is installed:
     ```powershell
     gh issue list --repo ouroborosity/ArchiveReader --label catalog-sorting --state open --limit 100 --json number,title,body,comments,url
     ```
   - Otherwise use the public GitHub REST API:
     `GET https://api.github.com/repos/ouroborosity/ArchiveReader/issues?labels=catalog-sorting&state=open&per_page=100`
     (and fetch `comments_url` for any issue with `comments > 0`).
   Extract every fenced ```` ```json catalog-report ```` block from each issue's `body` and `comments`. Track issue numbers per `seriesId` so resolved issues can be closed automatically via commit message (`Closes #N`).

2. **Local report queue:**
   Check if `data/sorting-reports.jsonl` exists and include any entries from it as well.

## 2. Run Full Diagnostic Dossiers Against `data/catalog-staging.db`

Run the builder's triage command:
```powershell
cargo run -p archive-builder -- triage-reports --file <path-to-merged-reports.json>
```
(Or `cargo run -p archive-builder -- triage-reports` directly for `data/sorting-reports.jsonl`, or `--series <id>` for ad-hoc checks.)

Inspect each dossier carefully:
- `storedContentType` / `storedCategories` / `storedSubpacks` vs. `proposed*`
- `packBreakdowns` — exact collections, tags, title/desc keywords, and penalties that chose `content_type`
- `categoryBreakdowns` — **exact** tag/name/title/desc hits that triggered each category (look closely for weak 1.0–1.5 spillover hits!)
- `topCollections`, `topTags`, `sampleTitles`, `sampleDescriptions`

## 3. Diagnose Systemic Root Causes (Do NOT Whack-a-Mole)

Never jump straight to `include_series` / `exclude_series` overrides! Classify every error into its root layer and check how many **sibling series** in `data/catalog-staging.db` share the same failure pattern:

1. **Category Spillover / Scoring Thresholds (`crates/builder/src/classify.rs` & `packs.toml`):**
   - Did a secondary category sneak into the top 3 via a noisy single word (e.g. `"video"`, `"art"`, `"car"`, `"home"`, `"screen"`, `"model"`, `"record"`) in a description or weak tag?
   - Prefer tightening ambiguous keywords, adding ratio/relative-threshold logic, or separating strong vs. weak category signals.
2. **Wrong Base `content_type` (`crates/builder/packs.toml` & `classify.rs`):**
   - Did a noisy IA collection (`zines_inbox`, `newsletters`, etc.) or weak title word beat a real magazine collection or signal?
   - Prefer tuning `collections`, `exclude_collections`, `exclude_keywords`, `weak_title_keywords`, or `collection_weight()`.
3. **Tag / Synonym / Noise Normalization (`crates/builder/src/classify.rs`):**
   - Missing entry in `NOISE_TAGS`, `synonym_fold()`, `collection_default_tag()`, or `DOMAIN_KEYWORDS`.
4. **Sub-Pack Mapping Rules (`crates/builder/subpacks.toml`):**
   - Whether a `(content_type, category)` combination belongs in a sub-pack.
5. **Last-Resort Per-Series Override (`subpacks.toml` `include_series` / `exclude_series`):**
   - Use ONLY when the series has genuinely blank/contradictory Internet Archive metadata that cannot be fixed by any general rule.

## 4. Verify Whole-Catalog Impact & Lock Into Golden Regression Suite

After editing `packs.toml`, `subpacks.toml`, and/or `classify.rs`:

1. **Dry-run whole-catalog diff** (inspect collateral moves before mutating the DB!):
   ```powershell
   cargo run -p archive-builder -- classify-diff --limit 50
   ```
   Review `subpackDeltas` and the highest-`issueCount` changed series. Confirm the generalized rule fixes sibling series cleanly without unintended collateral damage.

2. **Add every resolved series to `crates/builder/classification_golden.toml`** with `expected_content_type`, `expected_subpacks`, `forbidden_subpacks`, and a brief `note` (including GitHub issue `#` if applicable).

3. **Run the golden regression verifier and full test suite:**
   ```powershell
   cargo run -p archive-builder -- verify-golden
   cargo test -p archive-builder
   ```

## 5. Present Findings & Apply

Summarize for the user:
- Each reported series, why it landed in the wrong catalog, and where it now goes.
- The generalized rule changes made and their whole-catalog impact (`subpackDeltas` + notable sibling improvements).
- Ask before running `archive-builder reclassify` / `export`.
- For closing resolved GitHub issues, prepare/include `Closes #N` lines (one per resolved issue number) in the commit message so GitHub automatically closes them as completed and links them to the rule-fix commit on push.
