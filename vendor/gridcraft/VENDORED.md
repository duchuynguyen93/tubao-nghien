# GridCraft v0.20.0

[Upstream](https://github.com/storytold/gridcraft/tree/fc9fd456b70041e7beced6d295085b83349c3ea3), tag v0.20.0, commit fc9fd456b70041e7beced6d295085b83349c3ea3.
MIT OR Apache-2.0. LICENSE-MIT, LICENSE-APACHE, NOTICE, ATTRIBUTION.md and rustfmt.toml are copied.
No bundled font binaries. Adobe metrics notice in pdf/src/metrics.rs. Optional Noto Sans Arabic license from google/fonts ofl/notosansarabic/OFL.txt.

Copied core, formula, functions, calc, model, numfmt, math, xlsx, engine, chart, pdf.
Workspace manifest adapted at root, UI patches omitted and upstream lockfile pruned.
craft-libs pinned to 8fa4db64a9bb943520259ea95331a303ba788f21.

Local fix for #5294 in calc/src/recalc.rs. Repeat dynamic references when a spill disappears. No upstream PR code copied.

Local lookup and criteria indexes. No PR code imported. Design in docs/plans/vong-3-viec-1.md.
- core/src/value.rs: hash keys equal exactly when compare_text / compare_numbers say Equal.
- functions/src/index.rs (new), criteria.rs, math/criteria.rs: LookupIndex, CriteriaIndex and ifs_indexed;
  the final aggregation is shared with the original functions.
- calc/src/eval.rs, eval/call.rs, eval/indexed.rs (new), eval/reference_fns.rs, recalc/pass_host.rs: a range is
  reused only once settled: not iterating, no formula or Python cell in it pending, no array spilled in the pass
  meeting it. First read scans. Caps per pass: 4096 records of each kind, 1048576 block cells, 4194304 key cells.
- Wildcards, approximate modes and coercions keep library semantics.
Differential tests, scan toggle and hit counters in recalc.rs.
Round 2 (constant blocks, numeric keys only):
Release seconds on shared machine for A 5.466 → 0.550, B 482.625 → 4.156, BX 452.681 → 3.067,
BM 835.836 → 3.733 and D 105.849 → 7.568. See docs/do-goc.md and results/.

Local rewrite of model/src/store.rs. Design in docs/plans/vong-3-viec-2.md. Cells sit in blocks of 64 rows
by one column (occupancy mask and a dense vector), each block and each band behind an Arc, so editing a
column copies only that column's blocks. Public API, order and saved JSON unchanged. retained_bytes_against
charges only the blocks no longer shared; the undo budget is unchanged. The upstream store is kept in
model/src/store/old.rs for tests only.

Local change in xlsx/src/package.rs, read.rs, sheet_read.rs and python_part.rs: rows become cells as the parser
hands them over instead of being collected first. craft-libs is not modified.

Round 4, stage 3 (AI over MCP):
- calc/src/eval/reference_fns.rs: CELL("filename") answers `[file.xlsx]Sheet1` with no folder (Excel puts the
  folder first). The assertions of
  cell_filename_names_the_workbook_file (calc/src/tests.rs) and cell_filename_follows_the_file_the_workbook_lives_in
  (engine/src/tests.rs) follow.
- mcp/ copied from the same upstream commit, then: the TCP backend `Remote` and control_auth.rs dropped with their
  tests; `Server::branded(backend, Brand)` added (own name, instructions and descriptions, hidden tools, no
  `window`/`doc`, a `save_copy` tool that runs the host's `nghien.saveCopy`).

Vietnamese numbers and dates. Design in docs/plans/so-ngay-vi.md. The region is an argument of new `…_in`
functions, never state of a workbook or session; the old functions give the same results.
- core/src/region.rs: `vi-VN`; a prefix every month name shares (`tháng`) names no month.
- core/src/parse/region.rs (new, with tests): `parse_input_in`, `starts_formula_in`. Entry is checked
  strictly by the region's rules, then read by the en-US readers.
- numfmt/src/lib.rs, render.rs, calendar.rs: `format_value_in`, `format_general_fit_in`; the region reaches
  each token, and codes `m/d/yyyy` and `m/d/yyyy h:mm` show as its short date and date-time.
- formula/src/input.rs: `FormulaLocale::Semicolon` (English names, decimal-comma separators);
  tests/it/semicolon_input.rs.
- engine/src/display.rs, io.rs: `format_in`, `cell_text_in`, `range_text_in`, `formula_text_in`,
  `edit_text_in`, `range_html_in`.
- engine/src/cmd/edit.rs, edit/cell.rs, edit/clipboard.rs: `input_to_cell_in`, and a `region` parameter on
  `cell.set`, `edit.copy`, `edit.cut` and `edit.paste` only. Tests in tests/region_entry.rs.
  A number grouped the region's way in a formula (`1.500`) is `EngineError::AmbiguousNumber`
  (engine/src/lib.rs), never 1.5.

Saving large sheets:
- xlsx/src/sheet_rows.rs (new, with tests), sheet_write.rs, write.rs: rows become XML in batches instead of all
  being held as craft-xlsx rows (240 bytes a cell). The files are byte for byte the same.
