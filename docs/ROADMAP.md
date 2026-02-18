# Roadmap — What's Left and How Close We Are

Last updated: 2026-02-18

A brutally honest assessment of where apex stands relative to a
production-ready MHD Flasher clone.

---

## Current State: The Numbers

| Metric | Value |
|--------|-------|
| Rust source lines (apex core) | ~15,500 |
| Crates | 9 |
| Tests passing | 295 |
| RE findings verified | 12 major items |
| Firmware ROMs analyzed | 124 |
| XDF files validated | 102 |
| Mobile app lines (apex-mobile) | ~4,100 TS/TSX |
| Mobile app screens | 5 tabs + 3 settings |
| Mobile app components | 20+ shared reusable |

---

## What We HAVE (Working, Tested)

These components are implemented, tested, and verified against
commercial tool behavior:

| Component | Status | Notes |
|-----------|--------|-------|
| UDS protocol stack | **Done** | Session mgmt, security access, download/upload/transfer |
| Flash pipeline | **Done** | Pre-flight checks, erase, block transfer, CRC verify, reset |
| Write types | **Done** | Map, Full, Long, Stock variants |
| Backup & restore | **Done** | Full cal read via RequestUpload, CRC verification |
| FTDI/K+DCAN transport | **Done** | ISO-TP over serial |
| ENET/HSFZ transport | **Done** | TCP-based, BMW-proprietary framing |
| WiFi transport | **Done** | HSFZ over WiFi (MHD adapter compatible) |
| ECU type detection | **Done** | SGBM header parsing, sub-variant identification |
| Memory maps | **Done** | All 5 ECU types, cross-validated with MHD + BM3 |
| Security access | **Done** | CRC-32 LFSR key derivation, confirmed against BM3 |
| Checksum system | **Done** | Bosch10, SUM32, SUM16, CRC32 for MEVD17.2 and TC298 |
| cal_start detection | **Done** | DEADBEEF+36 for MEVD17.2, SGBM PST/DST for MG1/MD1 |
| Data logging | **Done** | Channel reading via UDS, CSV export |
| DTC read/clear | **Done** | Standard UDS DTC services |
| Adaptation reset | **Done** | 12 adaptation types |
| Tune format | **Done** | Raw BIN + APEX container format |
| Recovery system | **Done** | Session save/resume on interrupted flash |
| Progress reporting | **Done** | Phase-based callbacks |
| Safety checks | **Done** | Backup-before-flash, sector protection, voltage check |

---

## What's STUBBED (Code Exists, Doesn't Work Yet)

| Component | What Exists | What's Missing | Effort |
|-----------|-------------|----------------|--------|
| Flash options | 50+ options defined in enum | No ROM-specific patch addresses. Every option returns `OptionPatchNotImplemented`. Need per-ROM XDF map addresses + patch logic. | **80-120 hrs** |
| RSA signature | Interface defined | No actual crypto. OTS map verification and re-signing not implemented. | **20-30 hrs** |
| ROM database | Lookup infrastructure | Only test entries. Need real HW/SW ID to ECU type mappings from production ECUs. | **10-20 hrs** (needs hardware) |
| MultiMap/live switching | Types defined (`MapSlot`, `MapSwitchMethod`) | No runtime map switching. RAM addresses unknown. MHD+ steering wheel control not implemented. | **40-60 hrs** |
| KWP2000 protocol | `DiagProtocol::Kwp2000` modeled | Zero implementation. Entire KWP2000-on-CAN stack needed for N54. | **60-80 hrs** |

---

## What's COMPLETELY MISSING

These are features MHD has that apex has zero code for:

| Feature | MHD Has It | Impact | Effort |
|---------|-----------|--------|--------|
| **NRV2B compression** | Yes, required for flash transfer | **BLOCKER** -- ECU likely rejects uncompressed data | **20-30 hrs** |
| **Bootloader patching** | Yes, for OBD unlock | Needed for first-time unlock of MG1/MD1 ECUs | **60-100 hrs** |
| **OTS map system** | Yes, full AWS S3 integration | Map download, stage selection, compatibility checks | **40-60 hrs** |
| **Licensing/entitlement** | Yes, SKU-based | Purchase flow, feature gating, activation | **60-80 hrs** (app layer) |
| **Mobile app UI** | Yes, full Android/iOS | UI is ~95% built in apex-mobile (Expo/RN). Needs backend bridge only. | **40-80 hrs** (bridge layer) |
| **Backend API** | Yes, JWT auth, secure storage | Server for maps, licenses, telemetry | **80-120 hrs** (app layer) |
| **Advanced monitoring** | Yes, OxyPlot gauges | Real-time graphing, log management | **40-60 hrs** (app layer) |
| **JB4 integration** | Yes, MAP 0 check, BEF maps | Third-party hardware support | **20-30 hrs** |
| **Stock file generation** | Yes, updated stock BINs | Generate stock files for user editing | **10-20 hrs** |

---

## The Honest Assessment

### Can we flash an ECU today?

**No.** There are three blockers before the first real flash:

1. **NRV2B compression** -- The ECU bootloader almost certainly requires
   compressed data. We now know the exact algorithm (NRV2B, UCL v1.01,
   level 5) but haven't implemented it. Without this, `TransferData`
   blocks will likely be rejected.

2. **No hardware testing** -- Zero bytes have been sent to a real ECU.
   The protocol stack is tested against mocks only. We need to connect
   to a real B58 ECU and validate: session entry, DID reads, security
   access, and a non-destructive RequestUpload before attempting any
   write.

3. **ROM database** -- The flash pipeline gates MG1/MD1 writes on ROM
   database entries, and the database has only test entries. We need
   real ROM IDs from a connected ECU.

### What's the realistic timeline?

**To flash a calibration map to a B58 ECU (minimum viable product):**

| Task | Hours | Dependencies |
|------|-------|--------------|
| Implement NRV2B compression (params known) | 20-30 | None |
| Hardware: connect to ECU, validate protocol | 4-8 | Car + adapter |
| Hardware: populate ROM DB with real IDs | 2-4 | Car |
| Hardware: first test RequestUpload | 2-4 | Above |
| Hardware: first test calibration write | 4-8 | All above |
| **Total to first flash** | **~40-60 hrs** | |

**To reach MHD feature parity (full clone):**

| Category | Hours | Notes |
|----------|-------|-------|
| Core library completion | 150-200 | Compression, options, KWP2000, bootloader |
| Hardware validation | 20-40 | Real ECU testing, edge case discovery |
| Mobile app bridge layer | 40-80 | UI is 95% done; need API service, real data, error handling |
| Backend/licensing | 80-120 | Server, auth, map distribution |
| OTS map system | 40-60 | Map creation, testing, distribution |
| MultiMap/live features | 40-60 | RAM addresses, steering wheel control |
| Polish, testing, QA | 80-120 | Production hardening |
| **Total to full clone** | **~500-750 hrs** | |

That's roughly **3-5 months of full-time solo development** or
**6-10 weeks with a small team (2-3 devs)**.

### Where the RE got us

The reverse engineering work eliminated the biggest unknowns:

| Before RE | After RE | Impact |
|-----------|----------|--------|
| Unknown address model | Confirmed 0x80000000 for ALL ECUs | Saves weeks of guessing |
| Unknown checksum format | Both MEVD17.2 and TC298 fully decoded | Can fix checksums correctly |
| Unknown compression | NRV2B, level 5, UCL v1.01 | Know exactly what to implement |
| Unknown security access | CRC-32 LFSR confirmed identical | apex's algo is correct |
| Unknown cal_start method | Two working extraction methods | Can determine cal_start from any ROM |
| Unknown MPC5777M model | Same virtual address, 7.5 MB PFlash | No special handling needed |
| Unknown XDF addresses | Raw file offsets, +0x80000000 | Can use XDF data for patching |

Without this RE work, we'd be flying blind on every protocol detail.
Now the only unknowns are things that **require a car** to test.

### What to do next (prioritized)

1. **Implement NRV2B compression** -- parameters are fully known, this
   is pure implementation work. Use the UCL C library via FFI or port
   the algorithm to Rust.

2. **Get on the car** -- connect to the B58, validate the protocol stack
   end-to-end. This will either confirm everything works or reveal the
   remaining gaps.

3. **Flash options** -- integrate XDF map addresses into the patch system.
   This is the most user-facing feature gap. Each option needs per-ROM
   byte offsets from the XDF database (102 files already validated).

4. **Mobile app bridge** -- apex-mobile UI is 95% done. Build the
   API service layer to replace MockDataContext with real ECU comms.

---

## Comparison: apex vs MHD Feature Matrix

| Feature | MHD | apex | Gap |
|---------|-----|------|-----|
| Flash calibration (map write) | Yes | Library done, untested on hardware | Hardware test needed |
| Flash full (program + cal) | Yes | Library done | Compression + hardware |
| Backup/restore | Yes | Done | Hardware test |
| ENET/WiFi transport | Yes | Done | Hardware test |
| Security access | Yes | Done, verified correct | Hardware test |
| Checksum correction | Yes | Done, both formats | -- |
| NRV2B compression | Yes | **Not implemented** | 20-30 hrs |
| Flash options (50+) | Yes | **Stubbed** | 80-120 hrs |
| OBD unlock/bootloader | Yes | **Not implemented** | 60-100 hrs |
| OTS maps | Yes | **Not implemented** | 40-60 hrs |
| MultiMap/live | Yes | **Stubbed** | 40-60 hrs |
| KWP2000 (N54) | Yes | **Not implemented** | 60-80 hrs |
| Data logging | Yes | Basic done | 20-40 hrs for parity |
| DTC management | Yes | Done | -- |
| Mobile app | Yes | UI 95% done (apex-mobile, Expo/RN). Needs bridge. | 40-80 hrs |
| Licensing | Yes | **Not in scope** (closed layer) | 60-80 hrs |
| Backend API | Yes | **Not in scope** (closed layer) | 80-120 hrs |

### Bottom Line

The **core flashing engine** is ~80% done. The RE work closed most of
the protocol-level unknowns. The remaining 20% is NRV2B compression
and hardware validation.

The **user-facing product** (full MHD clone with app, maps, licensing)
is ~35-40% done. The mobile app UI is 95% complete (apex-mobile, Expo/RN,
~4,100 lines across 8 screens and 20+ components). What's left is the
bridge layer connecting the app to the Rust core, plus backend/licensing.

The hardest single remaining task is **flash options** -- turning the
50+ stubbed options into working ROM patches requires per-ROM address
databases built from the 102 XDF files we've already validated.

The highest-risk remaining unknown is **whether the ECU accepts our
protocol implementation at all**. Everything is based on RE and mocks.
The first real ECU connection will either validate months of work or
reveal fundamental issues. That test should happen as soon as possible.
