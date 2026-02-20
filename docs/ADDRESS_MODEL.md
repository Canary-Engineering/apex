# ECU Address Model — Definitive Reference

**Status:** Verified via cross-validation of MHD v5.18.0, Bootmod3 v3.1.1, MG Flasher v478 (11 stock bootloaders), and firmware binary analysis.
**Updated:** 2026-02-20 — Added bootloader sector verification from MG Flasher APK RE.

---

## 1. Address Spaces

BMW ECU firmware involves three distinct address spaces. Confusing them causes bricking.

### 1.1 Physical Processor Addresses

The microcontroller's hardware memory map.

| Processor | Flash Base | Total Flash | Endianness |
|-----------|-----------|-------------|------------|
| TriCore TC1796 (MSD80/81) | `0x80000000` | 2 MB internal | Little-endian |
| TriCore TC1797 (MEVD17.2) | `0x80000000` | ~2 MB internal | Little-endian |
| AURIX TC298 (MG1CS024/201) | `0x80000000` | up to 16 MB PFlash | Little-endian |
| NXP MPC5777M (MG1CS003) | `0x00800000` | 7.5 MB code flash | Big-endian |

### 1.2 UDS Logical Addresses (RequestDownload / RequestUpload)

The address sent to the ECU bootloader via UDS service 0x34/0x35.

For **all** BMW TriCore and MPC5777M ECUs:

```
UDS_address = 0x80000000 + flash_offset
```

The bootloader virtualizes the address space: even MPC5777M (physical base
`0x00800000`) accepts UDS addresses starting at `0x80000000`. Confirmed by
BM3's `fl5777.flConf` and `fl298.flConf` both using `TargetAddressOffset = 0`.

**Examples:**
- MG1CS003 cal_start at offset `0x130000` → UDS address `0x80130000`
- MSD80 cal_start at offset `0x080000` → UDS address `0x80080000`
- MG1CS003 flash_end at offset `0x910000` → UDS address `0x80910000`

### 1.3 Firmware Binary File Offsets

Raw byte positions in the `_original.bin` firmware dump. XDF `mmedaddress`
values use this space. These are **not** UDS addresses or physical addresses.

| ECU | Binary Size | BTL Range | PST Range | DST (Cal) Range |
|-----|-------------|-----------|-----------|-----------------|
| MG1CS003 (B58 Gen1) | 7.5 MB | 0x000000–0x03FFFF | 0x040000–0x67FFFF | 0x680000–0x77FFFF |
| MG1CS024 (B58 Gen2) | 8.0 MB | 0x000000–0x05FFFF | 0x060000–0x6FFFFF | 0x700000–0x7FFFFF |
| MEVD17.2.8 (S63 old) | 4.0 MB | 0x000000–0x00FFFF | 0x200000–0x3FFFFF | 0x010000–0x1FFFFF |
| MSD80 (N54) | 2.0 MB | — | — | 0x040000–0x07FFFF |

**Critical:** The binary file offset of the DST block varies per ROM version.
The `cal_start` is the offset where calibration data begins. MHD flashes
everything from `cal_start` to `flash_end`.

---

## 2. The `PFLASH_BASE` Constant

```rust
pub const PFLASH_BASE: u32 = 0x8000_0000;
```

This must be added to every address sent via UDS `RequestDownload` (0x34),
`RequestUpload` (0x35), and `RoutineControl` erase parameters (0x31).

### 2.1 Evidence

**MHD Flasher:** The 207-ROM table stores `cal_start` and `flash_end` as
offsets from `PFLASH_BASE`. When MHD sends a `RequestDownload`, it adds
`0x80000000` to these offsets.

**Bootmod3 Go agent:** Binary scan of `libgojni.so` reveals addresses in
the `0x80xxxxxx` range:
- `0x80080000` = MSD80 cal_start (`0x80000000 + 0x080000`)
- `0x80400000` = PFlash1 start on AURIX TC298
- `0x80800000` = 8 MB into PFlash

**RFTX Flasher:** Uses `0x800000` as `flash_start` (no `PFLASH_BASE`).
This is **incorrect** and inconsistent with both MHD and BM3.

---

## 3. Per-ROM `cal_start`

The calibration start address varies per ROM software version. A single
hardcoded value per ECU type is insufficient.

### 3.1 MHD ROM Table (207 entries)

| ECU Type | flash_end | ROMs | cal_start Range |
|----------|-----------|------|-----------------|
| MSD80/81 | 0x810000 | 13 | 0x080000–0x220000 |
| MSD85/87 | 0x860000 | 10 | 0x080000–0x8E0000 |
| MG1CS003 | 0x910000 | 30 | 0x130000–0xA40000 |
| MEVD17.2 | 0xC40000 | 8 | 0x090000–0x9C0000 |
| MEVD17.2v | 0xC60000 | 10 | 0x210000–0x9C0000 |
| MG1CS024 | 0x1C40000 | 4 | 0x0A0000–0x0E0000 |
| MD1/S58 | 0x1E10000 | 4 | 0x160000–0x240000 |
| MD1/S58b | 0x1E60000 | 13 | 0x480000–0x980000 |

### 3.2 Runtime Determination Methods

1. **SGBM header parsing** (primary): Parse the stock backup firmware
   for `#DME...#DST#` headers. The DST block start offset IS `cal_start`.
   Already implemented in `apex-common::sgbm`.

2. **ERCOSEK `DEADBEEF` extraction**: The firmware's self-describing
   checksum records contain address ranges that reveal `cal_start`.
   Already implemented in `apex-common::checksum`.

3. **DID 0x2501 query**: Ask the ECU directly for its memory segmentation
   table. Returns block start addresses and sizes. Not yet implemented.

4. **ROM version database**: Static lookup from SW part number to
   `cal_start`. Requires populating from MHD's 207-ROM table.

### 3.3 Calibration Size

The calibration size = `flash_end - cal_start`. This varies enormously:

- MG1CS003 newest ROMs: `0x910000 - 0x130000 = 0x7E0000` (7.8 MB)
- MG1CS003 oldest ROMs: `0x910000 - 0xA40000` → **negative** (these use
  a different flash_end, likely 0x780000)

MHD always flashes from `cal_start` to `flash_end` regardless of size.

---

## 4. XDF Address Translation

XDF files define table addresses as firmware binary file offsets
(`mmedaddress`). These are NOT UDS addresses.

### 4.1 Patching Flow

When applying flash options via XDF tables:

1. Load the full firmware binary (stock backup).
2. Overlay the tune data onto the firmware at the calibration region.
3. Apply XDF patches using raw `mmedaddress` values as buffer indices.
4. Extract `firmware[cal_start..cal_start + cal_size]` as the data to flash.
5. Send to ECU at UDS address `PFLASH_BASE + cal_start`.

### 4.2 Address Validation

All XDF tuning tables reside within the DST (calibration) block:
- B58 Gen1: XDF range `0x6851BE–0x77F760` (all within DST `0x680000–0x77FFFF`)
- ~22 tables at address `0x000000` are map-switch overlay placeholders, not real data

When patching a cal-region-only buffer (without the full firmware), XDF
addresses must be translated:

```
buffer_offset = xdf_address - cal_start
```

Where `cal_start` is the firmware binary offset of the calibration region.

---

## 5. Implementation in Apex

### 5.1 `MemorySector.start`

Stores the **flash offset** (not the UDS address). The UDS address is
computed as `PFLASH_BASE + start` at the point of use.

### 5.2 Flash Pipeline (`flash_ecu`)

```
plan.start = cal.start          // e.g., 0x130000
uds_addr = PFLASH_BASE + plan.start  // e.g., 0x80130000

uds.request_download(uds_addr, plan.size, 0x00)
uds.request_upload(uds_addr, plan.size)
erase_routine(uds_addr, plan.size)
```

### 5.3 Patch Engine

```
apply_options_with_xdf(buffer, options, ecu_id, xdf, cal_start)

// For each patch:
//   buffer_index = patch.xdf_address - cal_start
//   buffer[buffer_index..] = patch.data
```

---

## 6. ECU Sub-Variant Detection

The ECU sub-variant determines the correct memory map and flash procedure.
Detection is via SGBM header parsing of the stock firmware backup.

| SGBM ID | Processor | ECU Type | Flash Procedure |
|---------|-----------|----------|-----------------|
| MG1CS003 | NXP MPC5777M | MG1 | `fl5777` (BM3) |
| MG1CS024 | AURIX TC298 | MG1 | `fl298` (BM3) |
| MG1CS201 | AURIX TC298 | MG1 | `fl298` (BM3) |
| MEVD17.2 | TC1797 | MEVD17.2 | `fl172` (BM3) |
| MEVD17.2.8 | TC1797 | MEVD17.2 | `fl172` (BM3) |
| MSD80 | TC1796 | MSD80 | `fl172` (BM3) |

---

## 7. Checksum System

BMW uses the Bosch ERCOSEK self-describing checksum system.

- Records delimited by `0xDEADBEEF` sentinels
- Each record: `checksumFrom`, `checksumTo`, `checksumInit`, `checksumMask`,
  `checksumTarget`, `currentChecksumPointer`
- Supported algorithms: SUM16, SUM32, CRC32, Bosch10
- After patching, checksums must be recalculated and correction values
  updated at `currentChecksumPointer`
- Implemented in `apex-common::checksum`

---

## 8. Bootloader Sector (Verified)

The actual bootloader binary is significantly smaller than the "Bootloader"
sector defined in `EcuMemoryMap`. The memory map sector represents the
entire **protected region** (bootloader + program code) up to `cal_start`.

### 8.1 MG1/MD1 Bootloader Binary

Verified from 11 MG Flasher v478 stock bootloader binaries:

| Property | Value |
|----------|-------|
| Binary size | 229,088 bytes (`0x37EE0`) |
| Marker zone | `0x100-0x1FF` (256 bytes, zeroed in all stock) |
| Segment table | `0x200-0x2EF` (active data, varies per version) |
| RSA verify routine | `~0x4900` (code section) |
| All internal PFlash refs | `0x80xxxxxx` (confirms PFLASH_BASE) |

### 8.2 Protected Region vs Bootloader Binary

| ECU Type | Memory map "Bootloader" | Actual bootloader binary |
|----------|------------------------|------------------------|
| MG1 | `0x130000` (1.19 MB) | `0x37EE0` (224 KB) |
| MD1 | `0x160000` (1.38 MB) | ~224 KB (assumed same) |
| MEVD17.2 | `0x090000` (576 KB) | unknown |
| MSD80 | `0x080000` (512 KB) | unknown |

For calibration-only flashing, the memory map boundaries are correct.
For bootloader read/write ops, use `MG1_BOOTLOADER_BINARY_SIZE`.

See `docs/ECU_MEMORY_MAPS.md` for the full verified reference.

---

## 9. Safety Invariants

1. **Never send offsets without PFLASH_BASE.** The ECU bootloader expects
   addresses in the `0x80xxxxxx` range. Sending raw offsets may hit a
   different (valid) flash region and erase program code.

2. **Never hardcode cal_start per ECU type.** Each ROM version has a
   different PST/DST boundary. Always determine cal_start from the
   stock backup firmware at runtime.

3. **Never assume cal_size is constant.** The calibration region size
   equals `flash_end - cal_start`, which varies per ROM.

4. **Never write to the bootloader region during calibration flash.**
   The bootloader must not be modified by normal flash operations.
   Bootloader patching is a separate, feature-gated operation.

5. **Always verify ECU sub-variant.** An MG1CS003 (MPC5777M) has a
   different flash architecture than MG1CS024 (TC298). Using the wrong
   memory map will brick the ECU.

6. **Never scan bootloader offsets 0x200+ for unlock markers.** These
   contain active segment descriptor data in stock bootloaders. Only
   offsets within 0x100-0x1FF are valid marker locations.
