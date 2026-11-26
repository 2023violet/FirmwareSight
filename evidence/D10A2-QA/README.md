# D10a-2: the LTO-aware comparison in the real desktop window

ADR: [ADR-0043](../../09_ADR/ADR-0043-lto-aware-symbol-and-object-comparison.md). Decision record: `.ai/DECISIONS.md` G1.

- **Build:** the QA-identifier release build (`com.firmwaresight.desktop.qa`) of `feature/d10a2-desktop`. Binary SHA-256 `995dcde7e7829c56da758f877d75b47e86e3057ff73d6e7890831c1ac17eaca6`.
  - It was built before the last two wording fixes (the Pairing column's "unpaired" label and the localized separator). Both are covered by `compare.test.tsx`.
- **Operator:** Claude, on the Owner's Windows 10 host (zh-CN UI, WebView2).
  - The page was driven over CDP; file choices went through the native dialog with Win32 messages.
  - **Inputs** were recorded into the QA store with `fwsight analyze --record --store` and are kept:
    - the fixture pair `fixtures/elf/lto/{nolto,partial}`;
    - the reporting user's real pair: FalconFOC `rom-default` / `res-default`, hashes in [evidence/D10-LTO](../D10-LTO/README.md).
  - **Owner store** `%APPDATA%\com.firmwaresight.desktop\firmwaresight-p0.sqlite`: SHA-256 `5315f6a3e25ea1f9a207aa24770bb1e9e2ccb7ca4ca646afb7a1f65a00bc1f6e` before and after. Unchanged.
- **Screens:** [D10A2-QA-screens.zip](D10A2-QA-screens.zip), SHA-256 `5a6f0265243d9cfa4b21039e9ebb6ec391bcf617311156ff9c2f4a38ed8134c2`. It holds four PNGs: summary, symbols, objects and regions.

| # | Check | Result |
|---|---|---|
| W1 | Compare, FalconFOC pair: "链接时优化" block | PASS. Base: no LTO evidence. Target: 3 ltrans partitions, 42 objects outside LTO, 41 `.lto_priv` symbols. The per-function caveat is shown. Functions that disappeared total 30,892 bytes and functions that grew 18,998 bytes, plus 3 of unknown size. Which source objects a partition holds is Unknown |
| W2 | "发生了什么变化" | PASS. Symbols: +18 −116 ~451, 4 unpaired; 1,736 bookkeeping symbols not compared; 38 paired by pre-rename name; 62 binding changes (18 localized, 44 globalized); 6 unpaired clones |
| W3 | Symbols tab, filter `foc_current_step` | PASS. `foc_current_step_internal`: Pairing reads "LTO 改名 · 已全局化", the name cell notes the rename to `….lto_priv.0`, and the size change is +168 bytes |
| W4 | Objects tab | PASS. `LTO partitions` is one Changed row: Flash 93,259 → 87,289 B, with a note that 41 objects were compared as one group and the sources are Unknown. `libfalconfoc-wire.a` is named as having gone into the partitions. No `.ltrans` file name appears |
| W5 | Analyze, `fixtures/elf/lto/partial` with its MAP: region table | PASS. The new 跨度 (span) column: ROM 428 bytes with no gaps; RAM 200 bytes against 196 mapped, with a 4-byte gap at 0x20000004 |
| W6 | Analyze, 构成 (Composition) → ROM → `.text` | PASS. The `LTO partitions` node (280 bytes, observed) carries its reason; `anchor.o` (68 bytes) stays a separate object |
| W7 | Layout | PASS on the screenshots: no new colours or spacing, existing classes only, and the table stays within its scroll wrapper |
