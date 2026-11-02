# ECU Memory Maps — Verified Reference

**Status:** Verified via cross-validation of MHD v5.18.0 (207 ROMs), Bootmod3 v3.1.1 (Go agent),
MG Flasher v478 (11 stock bootloader binaries), and firmware binary analysis.

**Updated:** 2026-02-20

---

## 1. PFlash Base Address

```
PFLASH_BASE = 0x80000000
```

**Verification status: CONFIRMED**

All TriCore and MPC5777M BMW ECUs use `0x80000000` as the UDS logical base address
for `RequestDownload` (0x34) / `RequestUpload` (0x35). This is confirmed by:

- All 11 MG Flasher stock bootloader binaries contain internal pointers exclusively
  in the `0x80xxxxxx` range
- MHD's 207-ROM flash address table uses this base
- BM3's `fl5777.flConf` and `fl298.flConf` both use `TargetAddressOffset = 0`

The MPC5777M's physical code flash is at `0x00800000`, but the bootloader virtualizes
this to `0x80000000` for UDS access. Both processor families present identical UDS
address spaces.

---

## 2. Bootloader Sector

### 2.1 Actual Bootloader Binary

**Verification status: CONFIRMED (11 stock bootloader binaries from MG Flasher v478)**

| Property | Value | Source |
|----------|-------|--------|
| Flash offset | `0x000000` | All bootloaders start at offset 0 |
| Binary size | 229,088 bytes (`0x37EE0`) | Identical across all 11 binaries |
| Sector boundary | `0x38000` (14 × 16 KB) | Rounded to PFlash sector alignment |
| Entry pointer | `0x8005F7E0` (offset `0x05F7E0`) | Identical across all 11 |
| App code ref | `0x80080000` (offset `0x080000`) | Pointer to application code start |
| Max internal ref | `0x80100000` (offset `0x100000`) | Highest PFlash address in binary |

### 2.2 Bootloader Binary Internal Layout

Verified by hex analysis of all 11 MG Flasher stock binaries:

```
Offset       Size     Contents                              Verified
──────────── ──────── ───────────────────────────────────── ────────
0x000-0x01F  32 B     Header preamble (reset vector, ptrs)  ✓ all 11 identical
0x020-0x03F  32 B     Reserved (zeroed)                     ✓ all 11 zeroed
0x040-0x04D  14 B     SGBM block header:                    ✓ all 11
                        0x46-0x49: HW ID (e.g. 0x3E4B)
                        0x4A-0x4C: BTLD version
                        0x4D-0x4E: "BL" marker
0x050-0x06F  32 B     Version metadata + flags               ✓
0x070-0x0FF  144 B    RSA signature / hash block              varies per version
0x100-0x1FF  256 B    RESERVED — marker zone (zeroed)        ✓ all 11 zeroed
0x200-0x2EF  240 B    Segment descriptor table (active)      ✗ varies per version
0x2F0-0x2FF  16 B     Segment table padding (zeroed)         ✓ all 11 zeroed
0x300-0x7FF  1280 B   Extended segment data (active)         ✗ varies per version
0x800+                Executable code                        ✗ varies per version
~0x4900               RSA verification routine               ✓ confirmed via BM3 RE
```

### 2.3 Marker Zone (0x100-0x1FF)

This 256-byte region is reserved/zeroed in all stock bootloaders. Unlock tools
write their signatures here:

| Offset | Tool | Marker Pattern |
|--------|------|---------------|
| `0x1F0` | MHD+ | `MHD+` + version string |
| `0x1F0` | MHD basic | `MHD\x00` |
| `0x1F0` | BM3 | `BM3\x00` |
| `0x1F0` | 1769 | `1769` |
| `0x1E0` | (alternate) | Secondary slot within zone |
| `0x100` | (alternate) | Zone start, some tools |

**Invalid marker offsets** (contain active bootloader data in stock binaries):
- `0x200` — segment descriptor table
- `0x3F0` — extended segment data
- `0x400` — extended segment data
- `0x7F0` — varies between versions

### 2.4 RSA Verification Routine (~0x4900)

From BM3 RE (`fl5777.isPatched`), the RSA signature verification call site:

```
Stock:    00 26 5f f2 09 80   (branch to RSA verify subroutine)
Patched:  00 26 00 00 00 00   (NOP'd — RSA bypassed)
```

Preceded by `da 0e e9 ff` (6 bytes before the patch site). Found at approximately
offset `0x4900` in all stock bootloaders (exact offset varies ±0x50 by version).

Confirmed present in all 11 MG Flasher stock binaries (9 of 11 at `0x4922`/`0x4932`,
remaining 2 at nearby aligned offsets).

### 2.5 Protected Region vs Bootloader Binary

The `EcuMemoryMap` "Bootloader" sector in `ecu_type.rs` defines the entire
**protected region** (bootloader + program code) up to the calibration start.
This is larger than the actual bootloader binary:

| ECU Type | "Bootloader" sector size | Actual bootloader binary | Gap = program code |
|----------|------------------------|------------------------|--------------------|
| MG1 | `0x130000` (1.19 MB) | `0x37EE0` (~224 KB) | ~0.97 MB |
| MD1 | `0x160000` (1.38 MB) | ~224 KB (assumed) | ~1.16 MB |
| MEVD17.2 | `0x090000` (576 KB) | unknown | — |
| MSD80/81 | `0x080000` (512 KB) | unknown | — |

For **calibration-only flashing**, the full protected region boundary is correct —
everything before `cal_start` is off-limits.

For **bootloader read/write operations**, only the actual bootloader binary
(`0x37EE0` bytes for MG1/MD1) needs to be read/written.

---

## 3. Flash Extents Per ECU Type

**Verification status: CONFIRMED (MHD v5.18.0, 207 ROM definitions, cross-validated with BM3)**

| ECU Type | Engine(s) | Processor | Flash Extent | Hex |
|----------|-----------|-----------|-------------|-----|
| MSD80/81 | N54 | TC1796 | 8.06 MB | `0x810000` |
| MEVD17.2 | N55, S55, N13 | TC1797 | 12.25 MB | `0xC40000` |
| MG1CS003 | B58/B48 Gen1 | MPC5777M or TC298 | 9.06 MB | `0x910000` |
| MG1CS003 (MPC5777M, dump-verified) | B58 Gen1 | MPC5777M | 7.5 MB | `0x780000` |
| MG1CS024 | B58 Gen2 | TC298 | 28.25 MB | `0x1C40000` |
| MG1CS201 | S63 new, B48 Gen2 | TC298 | 9.06 MB | `0x910000` |
| MD1 | S58 | TC298 | 30.38 MB | `0x1E60000` |

### 3.1 MG1CS003 on MPC5777M — real image layout

**Verification status: CONFIRMED** from a real MHD full backup of a 2019 440i
(ROM `00003076501D02`) and all 11 bins in `BMW-XDFs/B58gen1` (6 ROMs).

| SGBM block | Flash offset | Size |
|---|---|---|
| BTL (bootloader) | `0x000000..0x040000` | 256 KB |
| PST (program) | `0x040000..0x680000` | 6.25 MB |
| DST (calibration) | `0x680000..0x780000` | 1 MB |

apex: `MG1CS003_MPC5777M_MEMORY_MAP` (cal_start `0x680000`), used by the ROM DB
for the ROMs with a reference bin and by `EcuSubVariant::Mg1cs003`. The
MHD-table `MG1_MEMORY_MAP` (`0x910000`, cal `0x130000`) does not match these
images and remains only for Gen1 ROMs without a verifying dump.

Same ROM ID does **not** mean the same DST: the 440i backup is
`…USA-ULEV125…AWD` (`R1C9J8I2BCEEY7`) while the reference
`00003076501D02_original.bin` is `…EU6…ROW-RWD` (`R1C9J8I2BCJQY8`), ~7 KB apart.
Build tunes on the car's own backup. Some `*_original.bin` files carry 0x100
bytes of trailing zero padding (`0x780100`).

---

## 4. Calibration Start Ranges

**Verification status: CONFIRMED (from MHD's 207-ROM table)**

The calibration start address varies per ROM software version. These are the
observed ranges from MHD's reverse-engineered ROM database:

| ECU Type | ROMs | cal_start min | cal_start max | flash_end |
|----------|------|--------------|--------------|-----------|
| MSD80/81 | 13 | `0x080000` | `0x220000` | `0x810000` |
| MEVD17.2 | 8 | `0x090000` | `0x9C0000` | `0xC40000` |
| MG1CS003 | 30 | `0x130000` | `0xA40000` | `0x910000` |
| MG1CS024 | 4 | `0x0A0000` | `0x0E0000` | `0x1C40000` |
| MD1/S58 | 4+13 | `0x160000` | `0x980000` | `0x1E60000` |

Cal size = `flash_end - cal_start`. This varies enormously — from ~192 KB to
~7.8 MB for MG1CS003 alone.

---

## 5. Communication Parameters

| ECU Type | Block Size | Transfer Size | Erase Required | Compressed |
|----------|-----------|--------------|----------------|------------|
| MSD80/81 | 16 KB (`0x4000`) | 512 B (`0x200`) | Yes | No |
| MEVD17.2 | 16 KB (`0x4000`) | 2 KB (`0x800`) | Yes | No |
| MG1 | 16 KB (`0x4000`) | 1 KB (`0x400`) | Yes | Yes (NRV2B) |
| MD1 | 16 KB (`0x4000`) | 1 KB (`0x400`) | Yes | Yes (NRV2B) |

Block size = PFlash sector granularity (erase unit).
Transfer size = max UDS `TransferData` (0x36) payload per block.

---

## 6. CAN / Diagnostic IDs

| ID | Direction | Value | Notes |
|----|-----------|-------|-------|
| Tester → ECU | Request | `0x6F1` | Standard BMW DCAN |
| ECU → Tester | Response (DME) | `0x6F9` | Standard BMW DCAN |

### Relevant DIDs

| DID | Service | Description |
|-----|---------|-------------|
| `0xF180` | ReadDataByIdentifier | Boot Software Identification (BTLD version) |
| `0xF187` | ReadDataByIdentifier | ECU Spare Part Number |
| `0xF188` | ReadDataByIdentifier | ECU Software Number (factory) |
| `0xF189` | ReadDataByIdentifier | Application Software Identification |
| `0xF190` | ReadDataByIdentifier | VIN (17 chars) |
| `0xF191` | ReadDataByIdentifier | Hardware Version |
| `0xF405` | ReadDataByIdentifier | Battery Voltage — used in monitoring channel presets (returns value / 10.0 = V) |
| `0x2501` | ReadDataByIdentifier | Memory Segmentation Table |
| `0x2504` | ReadDataByIdentifier | Flash Counter |
| `0xF40B` | ReadDataByIdentifier | OBD Readiness Status |
| `0xDD5C` | ReadDataByIdentifier | Battery Voltage — used by DmeInfo diagnostic aggregate (2-byte BE, ×0.1V) |

### Routine IDs

| ID | Description |
|----|-------------|
| `0xFF00` | Erase Flash Memory |
| `0xFF01` | Check Programming Dependencies |
| `0xFF02` | Erase Memory Sector |
| `0xFF03` | Check Programming Integrity |

---

## 7. Verification Evidence Summary

| Claim | MHD | BM3 | MG Flasher | Firmware | Status |
|-------|-----|-----|-----------|----------|--------|
| PFLASH_BASE = 0x80000000 | ✓ | ✓ | ✓ (bootloader pointers) | ✓ | **CONFIRMED** |
| Bootloader at offset 0x000000 | ✓ | ✓ | ✓ | ✓ | **CONFIRMED** |
| Bootloader binary = 229,088 B | — | — | ✓ (11 binaries) | — | **CONFIRMED** |
| Marker zone at 0x100-0x1FF | — | ✓ (patchLoaderWithMarker) | ✓ (all zeroed) | — | **CONFIRMED** |
| RSA patch at ~0x4900 | — | ✓ (fl5777.isPatched) | ✓ (pattern found) | — | **CONFIRMED** |
| MG1 flash_end = 0x910000 | ✓ (30 ROMs) | ✓ | — | — | **CONFIRMED** |
| MD1 flash_end = 0x1E60000 | ✓ (13 ROMs) | — | — | — | MHD only |
| MSD80 flash_end = 0x810000 | ✓ (13 ROMs) | ✓ | — | — | **CONFIRMED** |
| MEVD17.2 flash_end = 0xC40000 | ✓ (8 ROMs) | ✓ | — | — | **CONFIRMED** |
| 16 KB block size | ✓ | ✓ | — | — | **CONFIRMED** |
| Transfer sizes | ✓ | ✓ | — | — | **CONFIRMED** |
| Cal_start varies per ROM | ✓ (207 entries) | ✓ | — | ✓ (DEADBEEF) | **CONFIRMED** |
