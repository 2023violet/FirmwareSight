//! Damaged inputs end in a result or a typed error, never in a panic.
//!
//! Every input this crate reads comes from a user's build tree, so a truncated download, a file
//! written half-way by a crashed linker or a corrupted byte must not take the process down. Each
//! test below derives thousands of damaged copies of the committed fixtures with a fixed seed and
//! runs the parser on each inside `catch_unwind`. The seed is fixed, so a failure names a case
//! that reproduces on every machine; the case number and the damage are in the message.
//!
//! A debug build also turns integer overflow into a panic, so an unchecked size or offset in a
//! parser fails here even when a release build would have wrapped silently.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use firmwaresight_artifact::pipeline::{self, AnalysisRequest};
use firmwaresight_artifact::{dwarf, elf, map, stack_usage};
use firmwaresight_core::domain::identity::Sha256;
use firmwaresight_core::domain::sources;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the crate lives two levels under the repository root")
        .into()
}

fn read(relative: &str) -> Vec<u8> {
    std::fs::read(root().join(relative)).unwrap_or_else(|e| panic!("{relative}: {e}"))
}

/// xorshift64*: small, dependency-free and identical on every platform.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, bound: usize) -> usize {
        // The bound is at most a few hundred thousand, so the modulo bias does not matter here.
        usize::try_from(self.next() % bound.max(1) as u64).expect("below a usize bound")
    }
}

/// Runs `body` and turns a panic into a failure that names the case.
fn must_not_panic(case: &str, body: impl FnOnce()) {
    if catch_unwind(AssertUnwindSafe(body)).is_err() {
        panic!("{case}: the parser panicked instead of returning a result or an error");
    }
}

// ── ELF ─────────────────────────────────────────────────────────────────────────────────────

/// Values that make a size, an offset, a count or an index wrong in the ways a parser must survive.
const HOSTILE_WORDS: [u32; 7] = [
    0,
    1,
    0x7fff_ffff,
    0x8000_0000,
    0xffff_fff0,
    0xffff_ffff,
    0x0001_0000,
];

fn le_u16(bytes: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
}

fn le_u32(bytes: &[u8], at: usize) -> usize {
    usize::try_from(u32::from_le_bytes([
        bytes[at],
        bytes[at + 1],
        bytes[at + 2],
        bytes[at + 3],
    ]))
    .expect("u32 fits a usize on every supported host")
}

fn stomp(bytes: &mut [u8], at: usize, value: u32) {
    if let Some(slot) = bytes.get_mut(at..at + 4) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
}

/// Field offsets inside a 32-bit little-endian ELF that the parser follows to find everything else:
/// the header's table offsets, counts and string-table index, then every section header's name,
/// type, offset, size, link and entry size. Damage here is what reaches the DWARF and symbol code.
fn elf32_le_fields(bytes: &[u8]) -> Vec<usize> {
    // e_phoff, e_shoff, e_flags; e_phnum/e_shentsize and e_shnum/e_shstrndx as two u16 pairs.
    let mut fields = vec![0x1c, 0x20, 0x24, 0x2c, 0x30];
    if bytes.len() < 0x34 || bytes[4] != 1 || bytes[5] != 1 {
        return fields;
    }
    let (shoff, shentsize, shnum) = (
        le_u32(bytes, 0x20),
        le_u16(bytes, 0x2e),
        le_u16(bytes, 0x30),
    );
    for index in 0..shnum {
        let header = shoff + index * shentsize;
        if header + 40 > bytes.len() {
            break;
        }
        // sh_name, sh_type, sh_offset, sh_size, sh_link, sh_info, sh_entsize.
        fields.extend([0, 4, 16, 20, 24, 28, 36].map(|field| header + field));
    }
    fields
}

/// Damaged copies of one ELF: truncations, single-byte flips, hostile words at random offsets,
/// and hostile words in every structural field.
fn elf_mutants(bytes: &[u8], rng: &mut Rng) -> Vec<(String, Vec<u8>)> {
    let mut mutants = Vec::new();
    let len = bytes.len();
    for cut in (0..len.min(128))
        .step_by(3)
        .chain((0..48).map(|i| i * len / 48))
    {
        mutants.push((format!("truncated to {cut} bytes"), bytes[..cut].to_vec()));
    }
    for _ in 0..160 {
        let (at, flip) = (rng.below(len), 1 + rng.below(255));
        let mut copy = bytes.to_vec();
        copy[at] ^= u8::try_from(flip).expect("below 256");
        mutants.push((format!("byte {at} xor {flip:#04x}"), copy));
    }
    for _ in 0..80 {
        let (at, value) = (
            rng.below(len) & !3,
            HOSTILE_WORDS[rng.below(HOSTILE_WORDS.len())],
        );
        let mut copy = bytes.to_vec();
        stomp(&mut copy, at, value);
        mutants.push((format!("word at {at} = {value:#x}"), copy));
    }
    for at in elf32_le_fields(bytes) {
        for value in HOSTILE_WORDS {
            let mut copy = bytes.to_vec();
            stomp(&mut copy, at, value);
            mutants.push((format!("field at {at} = {value:#x}"), copy));
        }
    }
    mutants
}

/// The ELFs cover each reader the pipeline runs: symbols and sections (every fixture), DWARF
/// inline, layout, frame and source evidence (`dwarf/`, `layout/`, `frames/`, `sources/`), LTO partitions, armlink and
/// Clang output, the provenance note, a stripped image, and a long preamble.
const ELF_FIXTURES: [&str; 12] = [
    "fixtures/elf/p2-diff/target/firmware.elf",
    "fixtures/elf/dwarf/partial/firmware.elf",
    "fixtures/elf/dwarf/nolto/firmware.elf",
    "fixtures/elf/layout/v1-dwarf4/firmware.elf",
    "fixtures/elf/frames/v1/firmware.elf",
    "fixtures/elf/sources/one/firmware.elf",
    "fixtures/elf/lto/partial/firmware.elf",
    "fixtures/elf/d4-armlink/target/firmware.axf",
    "fixtures/elf/p5-compat/clang-arm/firmware.elf",
    "fixtures/elf/p5-compat/no-debug/firmware-stripped.elf",
    "fixtures/elf/provenance/dirty/firmware.elf",
    "fixtures/elf/p5-compat/long-preamble/firmware.elf",
];

#[test]
fn damaged_elfs_never_panic_the_elf_or_dwarf_readers() {
    let sha = Sha256::parse(&"0".repeat(64)).expect("64 lowercase hex digits");
    let mut rng = Rng(0x5eed_e1f0_0000_0001);
    let (mut parsed, mut refused) = (0_usize, 0_usize);
    for fixture in ELF_FIXTURES {
        let bytes = read(fixture);
        for (number, (damage, mutant)) in elf_mutants(&bytes, &mut rng).into_iter().enumerate() {
            must_not_panic(&format!("{fixture} case {number} ({damage})"), || {
                match elf::parse(&mutant, &sha) {
                    Ok(_) => parsed += 1,
                    Err(_) => refused += 1,
                }
                let _ = dwarf::evidence(&mutant);
                let _ = dwarf::source_evidence(&mutant);
            });
        }
    }
    // Both outcomes must occur, or the damage never reached past the header (all refused) or never
    // touched anything the parser reads (all parsed), and the test would prove nothing.
    assert!(
        parsed > 1_000 && refused > 1_000,
        "parsed {parsed}, refused {refused}"
    );
}

// ── MAP text ────────────────────────────────────────────────────────────────────────────────

/// Replacements for a number in a MAP: zero, the largest values, one past `u64`, and the forms a
/// half-written line leaves behind.
const HOSTILE_NUMBERS: [&str; 9] = [
    "0x0",
    "0xffffffff",
    "0xffffffffffffffff",
    "0x10000000000000000",
    "0x",
    "0xg",
    "18446744073709551616",
    "-1",
    "",
];

/// Byte ranges of every `0x…` literal and every run of decimal digits.
fn numbers(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        if bytes[i..].starts_with(b"0x") {
            i += 2;
            while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
                i += 1;
            }
        } else if bytes[i].is_ascii_digit() {
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
        } else {
            i += 1;
            continue;
        }
        spans.push((start, i));
    }
    spans
}

fn floor_char_boundary(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Damaged copies of one MAP: truncations, dropped, repeated and swapped lines, hostile numbers,
/// and stray characters, including a newline in the middle of a record.
fn map_mutants(text: &str, rng: &mut Rng) -> Vec<(String, String)> {
    let mut mutants = Vec::new();
    for i in 0..64 {
        let cut = floor_char_boundary(text, i * text.len() / 64);
        mutants.push((format!("truncated to {cut} bytes"), text[..cut].to_owned()));
    }
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    for _ in 0..90 {
        let at = rng.below(lines.len());
        let mut copy = lines.clone();
        let damage = match rng.below(3) {
            0 => {
                copy.remove(at);
                format!("line {at} dropped")
            }
            1 => {
                copy.insert(at, lines[at]);
                format!("line {at} repeated")
            }
            _ => {
                let other = (at + 1).min(lines.len() - 1);
                copy.swap(at, other);
                format!("lines {at} and {other} swapped")
            }
        };
        mutants.push((damage, copy.concat()));
    }
    let spans = numbers(text);
    for _ in 0..150 {
        let (start, end) = spans[rng.below(spans.len())];
        let value = HOSTILE_NUMBERS[rng.below(HOSTILE_NUMBERS.len())];
        let copy = format!("{}{value}{}", &text[..start], &text[end..]);
        mutants.push((format!("number at {start} = {value:?}"), copy));
    }
    for _ in 0..60 {
        let at = floor_char_boundary(text, rng.below(text.len()));
        let stray = ["\n", " ", "\t", "(", ")", "*", "[", "]", "\"", "-", "é"][rng.below(11)];
        let copy = format!("{}{stray}{}", &text[..at], &text[at..]);
        mutants.push((format!("{stray:?} inserted at {at}"), copy));
    }
    mutants
}

/// A trimmed ILINK map in the layout IAR Embedded Workbench for Arm writes. No IAR-produced file
/// is committed (the adapter's own tests carry a fuller one), so this copy exercises the same
/// reader: the banner, the `place in` ranges, a block, an initialized block and object rows.
const IAR_MAP: &str = "\
###############################################################################
#
# IAR ELF Linker V9.10.1.308/W64 for ARM                  19/Aug/2022  18:34:28
#
###############################################################################

*******************************************************************************
*** PLACEMENT SUMMARY
***

\"A0\":  place at address 0x800'0000 { ro section .intvec };
\"P1\":  place in [from 0x800'0000 to 0x801'ffff] { ro };
\"P2\":  place in [from 0x2000'0000 to 0x2000'4fff] {
          rw, block CSTACK };

  Section            Kind         Address    Size  Object
  -------            ----         -------    ----  ------
\"A0\":                                       0x10c
  .intvec            ro code   0x800'0000   0x10c  startup_stm32f103xb.o [1]
                             - 0x800'010c   0x10c

\"P1\":                                      0x1508
  .text              ro code   0x800'010c   0x6a8  main.o [1]
  .text              ro code   0x800'07b4    0x36  strlen.o [3]
  Initializer bytes  const     0x800'0800     0x8  <for P2-1>
                             - 0x800'0808   0x6fc

\"P2\", part 1 of 2:                           0x8
  P2-1                        0x2000'0000     0x8  <Init block>
    .data            inited   0x2000'0000     0x8  main.o [1]
                            - 0x2000'0008     0x8

\"P2\", part 2 of 2:                         0x400
  .bss               zero     0x2000'0008    0x20  ws2812b.o [1]
  CSTACK                      0x2000'0028   0x400  <Block>
                            - 0x2000'0428   0x420

*******************************************************************************
*** ENTRY LIST
***

[1] = C:\\Work\\WS2812B\\EWARM\\WS2812B\\Obj
[3] = rt7M_tl.a
";

#[test]
fn damaged_maps_never_panic_any_map_adapter() {
    let mut sources: Vec<(String, String)> = [
        "fixtures/elf/p2-diff/target/firmware.map",
        "fixtures/elf/p0-dual-region/firmware.map",
        "fixtures/elf/reserve/v1/firmware.map",
        "fixtures/elf/m2-objects/target/firmware.map",
        "fixtures/elf/lto/partial/firmware.map",
        "fixtures/elf/p5-compat/long-preamble/firmware.map",
        "fixtures/elf/d4-armlink/target/firmware.map",
    ]
    .into_iter()
    .map(|path| {
        let text = String::from_utf8(read(path)).expect("committed MAPs are UTF-8");
        (path.to_owned(), text)
    })
    .collect();
    sources.push(("the IAR sample".to_owned(), IAR_MAP.to_owned()));

    let mut rng = Rng(0x5eed_0a90_0000_0002);
    let (mut parsed, mut refused) = (0_usize, 0_usize);
    for (name, text) in &sources {
        // Each undamaged source must parse, so the damage below starts from a known-good file.
        assert!(map::parse_any(text).is_ok(), "{name} must parse undamaged");
        for (number, (damage, mutant)) in map_mutants(text, &mut rng).into_iter().enumerate() {
            must_not_panic(
                &format!("{name} case {number} ({damage})"),
                || match map::parse_any(&mutant) {
                    Ok(_) => parsed += 1,
                    Err(_) => refused += 1,
                },
            );
        }
    }
    assert!(
        parsed > 500 && refused > 50,
        "parsed {parsed}, refused {refused}"
    );
}

// ── .su rows ────────────────────────────────────────────────────────────────────────────────

#[test]
fn damaged_stack_usage_rows_never_panic_the_row_reader() {
    let mut rng = Rng(0x5eed_05a0_0000_0003);
    let mut rows = 0_usize;
    for fixture in [
        "fixtures/elf/frames/v1/main.su",
        "fixtures/elf/frames/v1-O0/main.su",
        "fixtures/elf/frames/v2/other.su",
    ] {
        let text = String::from_utf8(read(fixture)).expect("committed .su files are UTF-8");
        for line in text.lines() {
            let spans = numbers(line);
            let mut mutants: Vec<String> = (0..=line.len())
                .filter(|&cut| line.is_char_boundary(cut))
                .map(|cut| line[..cut].to_owned())
                .collect();
            for value in HOSTILE_NUMBERS {
                for &(start, end) in &spans {
                    mutants.push(format!("{}{value}{}", &line[..start], &line[end..]));
                }
            }
            for _ in 0..40 {
                let at = floor_char_boundary(line, rng.below(line.len() + 1));
                let stray = ["\t", ":", " ", ",", "é", "\u{0}"][rng.below(6)];
                mutants.push(format!("{}{stray}{}", &line[..at], &line[at..]));
            }
            for mutant in mutants {
                must_not_panic(&format!("{fixture} row {mutant:?}"), || {
                    let _ = stack_usage::parse_row(&mutant);
                });
                rows += 1;
            }
        }
    }
    assert!(rows > 1_000, "only {rows} damaged rows were tried");
}

// ── The whole pipeline ──────────────────────────────────────────────────────────────────────

/// The readers above run alone; this runs damaged ELF and MAP pairs through `pipeline::analyze`, so
/// the code that joins them (MAP addresses applied to ELF sections, the memory footprint, the
/// capability and evidence tables) also meets inputs that disagree with each other.
#[test]
fn damaged_elf_and_map_pairs_never_panic_the_pipeline() {
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("mutation-pipeline-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).expect("cargo's per-target temporary directory is writable");
    let mut rng = Rng(0x5eed_91be_0000_0004);
    let mut runs = 0_usize;
    for (elf_path, map_path) in [
        (
            "fixtures/elf/p2-diff/target/firmware.elf",
            "fixtures/elf/p2-diff/target/firmware.map",
        ),
        (
            "fixtures/elf/lto/partial/firmware.elf",
            "fixtures/elf/lto/partial/firmware.map",
        ),
        (
            "fixtures/elf/sources/one/firmware.elf",
            "fixtures/elf/sources/one/firmware.map",
        ),
        (
            "fixtures/elf/d4-armlink/target/firmware.axf",
            "fixtures/elf/d4-armlink/target/firmware.map",
        ),
    ] {
        let (elf_bytes, map_text) = (
            read(elf_path),
            String::from_utf8(read(map_path)).expect("UTF-8"),
        );
        let (elf_file, map_file) = (scratch.join("damaged.elf"), scratch.join("damaged.map"));
        let elf_cases = elf_mutants(&elf_bytes, &mut rng);
        let map_cases = map_mutants(&map_text, &mut rng);
        // Every fourth damaged ELF with the intact MAP, every fourth damaged MAP with the intact
        // ELF: enough to reach the join from both sides without writing thousands of files.
        let pairs =
            elf_cases
                .iter()
                .step_by(4)
                .map(|(damage, bytes)| (format!("ELF {damage}"), bytes.clone(), map_text.clone()))
                .chain(map_cases.iter().step_by(4).map(|(damage, text)| {
                    (format!("MAP {damage}"), elf_bytes.clone(), text.clone())
                }));
        for (damage, bytes, text) in pairs {
            std::fs::write(&elf_file, &bytes).expect("write the damaged ELF");
            std::fs::write(&map_file, &text).expect("write the damaged MAP");
            must_not_panic(&format!("{elf_path} + {map_path}, {damage}"), || {
                if let Ok(analysis) =
                    pipeline::analyze(&AnalysisRequest::new(&elf_file).with_map(&map_file))
                {
                    let _ = sources::split(
                        &analysis.sources,
                        Some(analysis.snapshot.objects()),
                        analysis.snapshot.memory(),
                    );
                }
            });
            runs += 1;
        }
    }
    std::fs::remove_dir_all(&scratch).expect("remove this test's own files");
    assert!(runs > 300, "only {runs} damaged pairs were tried");
}
