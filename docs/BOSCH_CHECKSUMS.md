# Bosch ERCOSEK Sector Checksum System

## Overview

Bosch ECUs running the ERCOSEK (Embedded Real-time Control Operating System -
Embedded Kernel) firmware contain a **self-describing checksum system**. The
firmware binary itself embeds a table of checksum records that define which
address ranges are protected, what algorithm to use, and what the expected
result should be.

When tuning modifies calibration data, the checksums become invalid. They must
be recalculated and corrected before flashing, or the ECU will reject the
modified firmware at boot.

**Source:** Reverse engineering of Bootmod3 v3.1.1 Go agent (`libgojni.so`),
cross-referenced with MHD v5.18.0 flash logic.

## Checksum Record Structure

Each checksum record (Bosch type: `boschErcosekSectorChecksumRecordType`) has:

| Field | Type | Description |
|-------|------|-------------|
| `checksumFrom` | u32 | Start address of data to checksum |
| `checksumTo` | u32 | End address of data to checksum |
| `checksumInit` | u32 | Initial accumulator value |
| `checksumMask` | u32 | Mask applied to final result |
| `checksumTarget` | u32 | Expected checksum value |
| `checksumIndex` | u32 | Record index in the table |
| `checksumFlags` | u32 | Algorithm selection flags |

Additional metadata per sector:

| Field | Description |
|-------|-------------|
| `currentChecksumPointer` | Address where correction value is stored |
| `previousChecksumPointer` | Previous correction value location |
| `checksumsAlgorithmIndex` | Algorithm type selector |

## Sentinel Value

The constant `0xDEADBEEF` is used as a sentinel/boundary marker in the
checksum record table within the firmware binary.

## Supported Algorithms

Four checksum algorithms are supported, selected by `checksumFlags` or
`checksumsAlgorithmIndex`:

| ID | Algorithm | Description |
|----|-----------|-------------|
| -- | SUM16 | 16-bit sum over address range |
| -- | SUM32 | 32-bit sum over address range |
| -- | CRC32 | CRC-32 (IEEE polynomial) |
| 10 | Bosch10 | Bosch proprietary 32-bit sum with mask |

## Bosch10 Algorithm (Reconstructed)

The "Bosch10" algorithm (`calculateChecksumBosch10`) is the primary checksum
used in Euro 5/6+ TriCore and MPC5777M-based BMW ECUs.

### Verification

```rust
fn verify_bosch10(data: &[u8], record: &ChecksumRecord) -> bool {
    let mut sum: u32 = record.checksum_init;
    let from = record.checksum_from as usize;
    let to = record.checksum_to as usize;

    for offset in (from..to).step_by(4) {
        let word = u32::from_le_bytes([
            data[offset],
            data[offset + 1],
            data[offset + 2],
            data[offset + 3],
        ]);
        sum = sum.wrapping_add(word);
    }

    let result = sum & record.checksum_mask;
    result == record.checksum_target
}
```

### Correction

When a checksum is invalid after calibration modification, a correction value
is computed and written to a designated "slack" location in the firmware:

```rust
fn fix_bosch10(data: &mut [u8], record: &ChecksumRecord) {
    let mut sum: u32 = record.checksum_init;
    let from = record.checksum_from as usize;
    let to = record.checksum_to as usize;

    // Zero out the correction pointer location before summing
    let ptr = record.current_checksum_pointer as usize;
    data[ptr..ptr + 4].copy_from_slice(&[0u8; 4]);

    for offset in (from..to).step_by(4) {
        let word = u32::from_le_bytes(
            data[offset..offset + 4].try_into().unwrap()
        );
        sum = sum.wrapping_add(word);
    }

    let result = sum & record.checksum_mask;
    if result != record.checksum_target {
        let correction = record.checksum_target.wrapping_sub(result);
        data[ptr..ptr + 4].copy_from_slice(&correction.to_le_bytes());
    }
}
```

### Key Implementation Notes

1. **The correction pointer MUST be within the checksummed range.** The
   `currentChecksumPointer` is an address inside `[checksumFrom, checksumTo)`
   where a 32-bit correction value can be written. This value is included in
   the sum, so it compensates for any modifications elsewhere in the range.

2. **Zero the correction pointer first.** Before computing the sum, set the
   4 bytes at `currentChecksumPointer` to zero. Then compute the delta
   between the computed result and the target. Write that delta at the
   pointer location.

3. **Endianness matters.** TriCore is little-endian. MPC5777M (PowerPC) is
   big-endian. The `ck298` module handles TriCore (LE) and `ck5777` handles
   MPC5777M (BE). The algorithm is the same, but word byte order differs.

4. **External flash offset correction.** ECUs with QSPI external flash need
   address adjustment when the checksum range spans the internal/external
   boundary. The `fixOffsetForExternalFlash` function handles this.

## Firmware Binary Structure (Discovered)

Firmware segments are delimited by the 8-byte marker pair
`0xFADECAFE 0xCAFEAFFE`. Each segment begins with a 24-byte (6 × u32 LE)
header followed by variable-length data (zero or more bytes).

### Segment Header Layout

| Word | flags=0x1000 (bootloader) | flags=0x1010 (program) | flags=0x1001 (calibration) |
|------|---------------------------|------------------------|---------------------------|
| 0    | correction_ptr (or 0)     | checksum_from          | correction_ptr (or 0)     |
| 1    | end_marker                | checksum_to            | prev_correction_ptr       |
| 2    | flags                     | flags                  | flags                     |
| 3    | checksum / index          | index (packed)         | init value (hash)         |
| 4    | from_addr (PFlash)        | correction_ptr         | from_addr (PFlash)        |
| 5    | to_addr (PFlash)          | prev_correction_ptr    | to_addr (PFlash)          |

### DEADBEEF Table Header

The `0xDEADBEEF` sentinel marks a table-level header with critical metadata:

| Offset | Field | Example |
|--------|-------|---------|
| +0     | DEADBEEF sentinel | `0xDEADBEEF` |
| +4     | PST start (PFlash) | `0x80018000` |
| +8     | PST marker (PFlash) | `0x80018074` |
| +12..+24 | Signature hash (4 words) | varies |
| +28    | Flags | `0x00000040` |
| +32    | PST code size | `0x0015FC04` |
| +36    | **Calibration start (PFlash)** | `0x80200000` |
| +40    | PST code end (PFlash) | `0x8017FC00` |
| +44    | Checksum pointer 1 | `0x8002009C` |
| +48    | Checksum pointer 2 | `0x80020098` |

### Firmware Validation Results

Scanned 124 firmware BINs across all ECU families:

| ECU Family | FADECAFE Pairs | DEADBEEF | Checksum Records | cal_start Source |
|------------|----------------|----------|------------------|-----------------|
| MEVD17.2 (N55/S55/N13) | 11 per ROM | 4 | 5 clean records | DEADBEEF +36 |
| MEVD17.2.8 (S63 older) | 11 per ROM | 4 | 5 clean records | DEADBEEF +36 |
| MG1CS003 (B58 Gen1) | 0 | 0 (1 BE) | 0 | SGBM PST/DST boundary |
| MG1CS024 (B58 Gen2) | 0 | 1 | 0 | SGBM PST/DST boundary |
| MG1CS201 (S63 newer) | 0 | 0 | 0 | SGBM PST/DST boundary |
| MG1CS049 (S58) | 0 | 1 | 0 | SGBM PST/DST boundary |
| MSD80/81 (N54) | 0 | 0 | 0 | Not found in firmware |
| N20 (MEVD17.2) | 6-8 FADECAFE | 0 | TBD | Not found in firmware |

### Verified Checksums

- **Segment 0 (flags=0x1000, bootloader):** `SUM32(0x78..0x203) = 0` — VALID
  across all MEVD17.2 ROMs. Confirms SUM32 with target=0 for bootloader records.

### cal_start Values Extracted from Firmware

| ROM ID | ECU | cal_start (PFlash) | cal_start (offset) |
|--------|-----|--------------------|--------------------|
| 00000D07596401 | MEVD17.2 | 0x80200000 | 0x200000 |
| All other N55/S55 | MEVD17.2 | 0x80220000 | 0x220000 |
| All S63 (older) | MEVD17.2.8 | 0x80220000 | 0x220000 |
| All B58 Gen1 | MG1CS003 | — (SGBM) | 0x680000 |
| All B58 Gen2 | MG1CS024 | — (SGBM) | 0x700000 |
| All S63 (newer) | MG1CS201 | — (SGBM) | 0x700000 |
| All S58 | MG1CS049 | — (SGBM) | 0x700000 |

## Extracting Checksum Records from Firmware

The `parse_ercosek()` function in `apex-common/src/checksum.rs` implements
the full extraction pipeline:

1. Scan for `FADECAFE CAFEAFFE` delimiter pairs
2. Parse each 24-byte segment header between delimiters
3. Filter to metadata-only segments (total_size == 24 bytes)
4. Interpret headers as `ChecksumRecord` based on flags field
5. Extract `cal_start` from `DEADBEEF` table header at offset +36

No external database of checksum locations is needed per ROM version —
the firmware is self-describing.

## TC298/AURIX Checksum Format (B58, S58, S63 newer)

TC298-based ECUs do **NOT** use FADECAFE delimiters. Instead, checksums
are stored in a fixed-offset table near the start of the firmware binary.

### Table Location

| Offset | Size | Field |
|--------|------|-------|
| 0x03 | 1 byte | Type/flag byte |
| 0x08 | 4 bytes | Header field 1 |
| 0x0C | 4 bytes | Header field 2 |
| 0x13 | 1 byte | **Record count** |
| 0x50 | 16 × N | Checksum records |

### Record Format (16 bytes each, little-endian)

| Offset | Size | Field |
|--------|------|-------|
| +0x00 | u32 | checksumFrom (top byte = flags, lower 24 bits = address) |
| +0x04 | u32 | checksumTo (top byte = flags, lower 24 bits = address) |
| +0x08 | u32 | checksumInit/Mask (MSB at +0x0B = type discriminator) |
| +0x0C | u32 | checksumTarget |

### Address Encoding

The top byte of checksumFrom and checksumTo contains type/flag information.
BM3's `fixChecksumOnRecord` masks it off:

```
BIC R0, R0, #0xFF000000    ; actual_address = raw & 0x00FFFFFF
```

### Type Discriminator

The byte at record offset +0x0B (MSB of word 2) selects the algorithm:

| Byte | Algorithm | Function |
|------|-----------|----------|
| 0xB5 | CRC-32 (Motorola) | `calculateCrcMotorola` |
| 0x78 | Bosch10 | `calculateChecksumBosch10` |
| other | Bosch10 (default) | fallback |

CRC-32 uses polynomial `0xEDB88320` (reflected IEEE) with final inversion.

### External Flash Offset Correction

Both `ck298` and `ck5777` apply this before computing checksums:

```
if address > 0x800000:
    address -= 0x600000
```

The 8 MB firmware binary packs internal PFlash (0x000000–0x7FFFFF) followed
by external QSPI flash data. Addresses beyond 8 MB are corrected back.

### Sentinel Insertion

`insertRequiredDataBlocksMg1Aurix` writes three patterns at sector boundaries:

| Pattern | Value | Written At |
|---------|-------|------------|
| DEADBEEF | 0xDEADBEEF | Sector starts (0x28000, 0x80000, 0x700000) |
| FEEDAFFE | 0xFEEDAFFE | Sector end - 32 bytes |
| 0x180E82BB | — | Sector end - 4 bytes |

These are **data blocks required by the MG1 AURIX flash process**, NOT
checksum table markers. They are inserted by the flash tool, not natively
present in the firmware.

### Firmware Recognition (isSupported)

`ck298.isSupported` validates by:
1. Searching for "MG1CS201", "MG1CS024", or "MG1CS049" strings
2. Checking firmware size >= 0x28000 (160 KB)
3. Verifying signature bytes: 0xEF at offsets 0x28000, 0x80000, 0x700000;
   0x70 at offset 0x700100

## MG1CS003 / MPC5777M: SGBM block CRC-32

MPC5777M images have **no** ERCOSEK (`FADECAFE`) records, so `parse_ercosek` /
`fix_checksums` find nothing on them. Each SGBM block instead carries a CRC-32
trailer. Header at block start + `0x100` (big-endian):

| Offset | Field |
|---|---|
| `+0x00` | magic `0x02000050` BTL / `0x02000060` PST / `0x02000070` DST |
| `+0x04` | trailer address (SGBM address; flash offset = addr − `0x09000000`) |
| `+0x08` | next block start (SGBM address; `0` on the last block) |

CRC-32/IEEE (reflected `0xEDB88320`, init/xorout `0xFFFFFFFF`) over
`[block + 0x100, trailer + 0x518)`, stored big-endian at `trailer + 0x518`
(DST on B58 Gen1: `0x77FCF8`). A 0x40-byte value follows (likely the
signature; not verified here).

Verified on BTL, PST and DST of a real 440i MHD backup and every bin in
`BMW-XDFs/B58gen1`. apex: `checksum::{sgbm_block_crc, verify_sgbm_block_crcs,
fix_sgbm_block_crc}`; `flash_ecu` recomputes the DST CRC for MG1CS003 and
**refuses to flash** if the calibration buffer has no SGBM header.

## BM3 Implementation Architecture

BM3 has three checksum modules:

| Module | MCU | Endianness | ECU Types | Record Size |
|--------|-----|-----------|-----------|-------------|
| `ck172` | TC1797 | Little-endian | MEVD17.2 (N55/S55/N13/N20) | Variable (FADECAFE) |
| `ck298` | Aurix TC298 | Little-endian | MG1CS003/024/201/049 | 16 bytes fixed |
| `ck5777` | NXP MPC5777M | Big-endian | MG1CS003 (PowerPC) | 16 bytes fixed |

Key structural differences:

| Property | ck172 (MEVD17.2) | ck298 (TC298) | ck5777 (MPC5777M) |
|----------|------------------|---------------|-------------------|
| Table location | FADECAFE scan | Fixed offset 0x50 | Fixed offset 0x50 |
| Record count | Delimiter-bounded | Byte at 0x13 | Byte at 0x13 |
| Go struct | — | 36 bytes (9 × u32) | 32 bytes (8 × u32) |
| Mask field | u32 | u32 | u16 |
| Byte order | LE | LE | BE |
| Has patchOBDReading | No | Yes | No |

Separate checksum calculators exist for older ECUs:

- `csCalc172` — for MEVD17.2 (using innerCrc32, calcSyncBlocks, sums)
- `csCalcEdc17` / `csCalcEdc17c76` — for EDC17 diesel ECUs

## Verification Log Messages

BM3 logs checksum operations with these format strings:

```
"CRC32 %08X-%08X - OK"            -- CRC32 verification passed
"CRC32 %08X-%08X - FIXED"         -- CRC32 corrected
"CRC32 %08X-%08X - NOT OK"        -- CRC32 correction failed
"SUM16 %08X-%08X - OK/FIXED/NOT OK"
"SUM32 %08X-%08X - OK/FIXED/NOT OK"
"SYNC  %08X/%08X - OK/NOT OK"     -- sync checksum (/ separator)
"INNER CRC32 CALC %08X"           -- inner CRC calculation
"Fixing csum at %X, value: %d"    -- correction value written
"Checksums fixed. Verification: Checksums found %d, All OK!"
"Checksums not fixed, verification error"
```

## Status

- **Algorithm reconstruction: COMPLETE** — Bosch10, SUM32, SUM16, CRC32
  implemented in `apex-common/src/checksum.rs`.
- **MEVD17.2 record parsing: IMPLEMENTED** — `parse_ercosek()` extracts
  segments, checksum records, and `cal_start` from FADECAFE-delimited firmware.
- **TC298/AURIX record parsing: IMPLEMENTED** — `parse_tc298_checksums()`
  extracts fixed-offset checksum records with type discriminator decoding.
- **Endianness handling: IMPLEMENTED** — Both LE (TriCore) and BE (MPC5777M)
  variants of `verify_bosch10` and `fix_bosch10` are available.
- **Firmware validation: PARTIAL** — Bootloader checksum (flags=0x1000)
  verified as SUM32=0 on real MEVD17.2 firmware. Program checksums
  (flags=0x1010) need more investigation into correction pointer semantics.
- **cal_start extraction: IMPLEMENTED** — Extracted from DEADBEEF+36 for
  MEVD17.2, from SGBM PST/DST boundary for MG1/MD1 ECUs.
- **External flash offset: IMPLEMENTED** — `fix_offset_for_external_flash()`
  applies the `addr > 0x800000 → addr - 0x600000` correction.
