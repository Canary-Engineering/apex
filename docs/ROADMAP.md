# Roadmap — What's Left and How Close We Are

Last updated: 2026-02-20

A brutally honest assessment of where apex stands relative to a
production-ready MHD Flasher clone.

---

## Current State: The Numbers

| Metric | Value |
|--------|-------|
| Rust source lines (apex core) | ~30,700 |
| Crates | 12 |
| Tests passing | 556 |
| Security audit rounds | 5 (85+ fixes) |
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
| Post-flash sequence | **Done** | Coding save/restore, DTC clear, default session |
| Write types | **Done** | Map, Full, Long, Stock variants + auto-detection |
| Write type detection | **Done** | `detect_write_type()` + `pre_flash_warnings()` |
| Backup & restore | **Done** | Full cal read via RequestUpload, CRC verification |
| FTDI/K+DCAN transport | **Done** | ISO-TP over serial |
| ENET/HSFZ transport | **Done** | TCP-based, BMW-proprietary framing |
| WiFi transport | **Done** | HSFZ over WiFi (MHD adapter compatible) |
| ECU type detection | **Done** | SGBM header parsing, sub-variant identification |
| Memory maps | **Done** | All 5 ECU types, cross-validated with MHD + BM3 |
| Security access | **Partial** | MG1 supplier RSA path verified from managed IL; programming paths still need hardware confirmation |
| Checksum system | **Done** | Bosch10, SUM32, SUM16, CRC32 for MEVD17.2 and TC298 |
| cal_start detection | **Done** | DEADBEEF+36 for MEVD17.2, SGBM PST/DST for MG1/MD1 |
| Data logging | **Done** | DID + RAM address channels, CSV export, .canarylog |
| DTC read/clear | **Done** | Standard UDS DTC services |
| DTC code history | **Done** | Persistent tracking with JSON storage |
| Adaptation reset | **Done** | 12 adaptation types |
| Tune format | **Done** | Raw BIN + APEX container format |
| Recovery system | **Done** | Session save/resume on interrupted flash |
| Progress reporting | **Done** | Phase-based callbacks |
| Safety checks | **Done** | Backup-before-flash, sector protection, voltage check |
| NRV2B compression | **Done** | UCL NRV2B-99, ~60-80% transfer reduction for MG1/MD1 |
| ROM database | **Done** | 96 real ROM entries + 4 test entries |
| Flash options (46+) | **Done** | XDF-backed resolvers for all variants |
| RSA signature verify | **Done** | PKCS#1 v1.5 + SHA-256 for OTS tune maps |
| Diagnostics (DmeInfo) | **Done** | Battery voltage, flash counter, OBD readiness, VIN, SW |
| Connection verify | **Done** | `verify_connection()` DID 0xF186 liveness check |
| Unit conversions | **Done** | PSI/BAR/kPa, °C/°F, km/h/mph |
| Alert thresholds | **Done** | Per-channel min/max gauge alerts |
| Vehicle database | **Done** | 14+ BMW vehicles with chassis/engine mapping |
| Menu FSM | **Done** | MHD+ 3-page steering wheel menu state machine |
| Memory services | **Done** | ReadMemoryByAddress (0x23), WriteMemoryByAddress (0x3D) |
| IO Control | **Done** | InputOutputControlByIdentifier (0x2F) |
| MapSwitchBase | **Done** | Template loading for MHD+ calibration extension |
| FFI/mobile bridge | **Done** | 30+ extern "C" functions, full JNI + Kotlin bridge for Android |

---

## What's STUBBED (Code Exists, Doesn't Work Yet)

| Component | What Exists | What's Missing | Effort |
|-----------|-------------|----------------|--------|
| MultiMap/live switching | Full type system, menu FSM, UDS services (0x23, 0x3D, 0x2F), MapSwitchBase template, live_adjust executor, FFI `apex_switch_map` | RAM addresses remain placeholders (0x00000000) pending RE. DME-side code blobs for menu FSM still need RE. | **20-30 hrs** |
| KWP2000 protocol | Service IDs, session types, NRC codes, MSD80 constants, `Kwp2000Client<T>` stub | Full KWP2000-on-CAN client implementation. Transport-level protocol handling. | **60-80 hrs** |

---

## What's COMPLETELY MISSING

These are features MHD has that apex has zero code for:

| Feature | MHD Has It | Impact | Effort |
|---------|-----------|--------|--------|
| **Bootloader patching** | Yes, for OBD unlock | Needed for first-time unlock of MG1/MD1 ECUs. Types and read/validate exist; patch logic is missing. | **40-60 hrs** |
| **Licensing/entitlement** | Yes, SKU-based | Purchase flow, feature gating, activation | **60-80 hrs** (app layer) |
| **Mobile app UI** | Yes, full Android/iOS | UI is ~95% built in apex-mobile (Expo/RN). Bridge layer largely wired (35+ TS API functions, Kotlin bridge, context ops). Remaining: real data streaming, flash progress callbacks. | **10-20 hrs** (remaining bridge) |
| **Backend API** | Yes, JWT auth, secure storage | Server for maps, licenses, telemetry | **80-120 hrs** (app layer) |
| **Advanced monitoring** | Yes, OxyPlot gauges | Real-time graphing, log management | **40-60 hrs** (app layer) |
| **JB4 integration** | Yes, MAP 0 check, BEF maps | Third-party hardware support | **20-30 hrs** |

---

## The Honest Assessment

### Can we flash an ECU today?

**Almost.** The software blockers are resolved — NRV2B compression is
implemented, ROM database has 96 real entries, all 46+ flash options
have XDF-backed resolvers, and 5 rounds of security auditing have
hardened the entire protocol/transport/FFI stack (85+ fixes, 556 tests
passing, 0 warnings). One blocker remains:

1. **No hardware testing** -- Zero bytes have been sent to a real ECU.
   The protocol stack is tested against mocks only (556 tests passing).
   We need to connect to a real B58 ECU and validate: session entry,
   DID reads, security access, and a non-destructive RequestUpload
   before attempting any write.

### What's the realistic timeline?

**To flash a calibration map to a B58 ECU (minimum viable product):**

| Task | Hours | Dependencies |
|------|-------|--------------|
| Hardware: connect to ECU, validate protocol | 4-8 | Car + adapter |
| Hardware: first test RequestUpload (backup) | 2-4 | Above |
| Hardware: first test calibration write | 4-8 | All above |
| **Total to first flash** | **~10-20 hrs** | |

**To reach MHD feature parity (full clone):**

| Category | Hours | Notes |
|----------|-------|-------|
| KWP2000 bench validation (N54) | 10-20 | Client done; verify wire behavior + MSD80 seed/key on hardware |
| Bootloader patching | 40-60 | Unlock detection, patch application |
| MultiMap RAM addresses | 20-30 | Requires RE of DME-side code |
| Hardware validation | 20-40 | Real ECU testing, edge case discovery |
| Mobile app bridge layer | 10-20 | Bridge largely wired; remaining: real data streaming, flash callbacks |
| Backend/licensing | 80-120 | Server, auth, map distribution |
| Polish, testing, QA | 60-80 | Production hardening |
| **Total to full clone** | **~270-430 hrs** | |

That's roughly **2-3 months of full-time solo development** or
**4-6 weeks with a small team (2-3 devs)**.

### Where the RE got us

The reverse engineering work eliminated the biggest unknowns:

| Before RE | After RE | Impact |
|-----------|----------|--------|
| Unknown address model | Confirmed 0x80000000 for ALL ECUs | Saves weeks of guessing |
| Unknown checksum format | Both MEVD17.2 and TC298 fully decoded | Can fix checksums correctly |
| Unknown compression | NRV2B implemented, level 5, UCL v1.01 | Compression integrated into flash pipeline |
| Unknown security access | MG1 supplier RSA chain + key table recovered from IL | Supplier path is verified; programming paths still need hardware |
| Unknown cal_start method | Two working extraction methods | Can determine cal_start from any ROM |
| Unknown MPC5777M model | Same virtual address, 7.5 MB PFlash | No special handling needed |
| Unknown XDF addresses | Raw file offsets, +0x80000000 | All 46+ options use XDF-backed resolvers |

Without this RE work, we'd be flying blind on every protocol detail.
Now the only unknowns are things that **require a car** to test.

### What to do next (prioritized)

1. **Get on the car** -- connect to the B58, validate the protocol stack
   end-to-end. This will either confirm everything works or reveal the
   remaining gaps. This is the single highest-value task.

2. **KWP2000 bench validation** -- N54 MSD80/MSD81. `Kwp2000Client`
   is implemented (session mgmt, 0x27 security access reusing the shared
   `KeyDerivation` trait, 0x34/0x36/0x37 download with block-counter
   tracking, 0x23 memory read, routines) and unit-tested against a mock
   transport. Remaining: verify the wire behavior against a real DME and
   confirm the MSD80 XOR seed/key constants.

3. **MultiMap RAM addresses** -- resolve the placeholder 0x00000000
   addresses for the live adjustment system. Requires bench RE with
   IDA/Ghidra on a DME firmware binary.

4. **Mobile app bridge** -- apex-mobile bridge layer is largely wired
   (35+ TS API functions, JNI/Kotlin bridge, all screens connected to
   context). Remaining: real-time data streaming and flash progress callbacks.

---

## Comparison: apex vs MHD Feature Matrix

| Feature | MHD | apex | Gap |
|---------|-----|------|-----|
| Flash calibration (map write) | Yes | **Done** (untested on hardware) | Hardware test needed |
| Flash full (program + cal) | Yes | **Done** with NRV2B compression | Hardware test |
| Post-flash sequence | Yes | **Done** (coding save/restore, DTC clear) | -- |
| Write type detection | Yes | **Done** (`detect_write_type()`) | -- |
| Backup/restore | Yes | **Done** | Hardware test |
| ENET/WiFi transport | Yes | **Done** | Hardware test |
| Security access | Yes | **Partial** (MG1 supplier verified, other paths pending) | Hardware test + routing integration |
| Checksum correction | Yes | **Done**, both formats | -- |
| NRV2B compression | Yes | **Done** | -- |
| Flash options (46+) | Yes | **Done** (XDF-backed resolvers) | -- |
| OBD unlock/bootloader | Yes | **Partial** (read/validate done, patch logic missing) | 40-60 hrs |
| MultiMap composition | Yes | **Done** (`compose_multimap()`) | OTS catalog lives in app layer |
| MultiMap/live switching | Yes | **Partial** (executor done, RAM addresses placeholder) | 20-30 hrs RE |
| KWP2000 (N54) | Yes | **Done** (client: session, security access, download/transfer, memory read, routines; untested on hardware) | Hardware test |
| Data logging | Yes | **Done** (DID + RAM, CSV, .canarylog, units, alerts) | -- |
| DTC management | Yes | **Done** (read/clear + code history) | -- |
| Diagnostics (DmeInfo) | Yes | **Done** (battery, flash counter, OBD readiness) | -- |
| Vehicle database | Yes | **Done** (14+ vehicles) | -- |
| Mobile app | Yes | UI 95% done. Bridge 80% wired. | 10-20 hrs |
| Licensing | Yes | **Not in scope** (closed layer) | 60-80 hrs |
| Backend API | Yes | **Not in scope** (closed layer) | 80-120 hrs |

### Bottom Line

The **core flashing engine** is ~95% done. NRV2B compression is
implemented, all 46+ flash options have XDF-backed resolvers, the ROM
database has 96 real entries, and post-flash orchestration matches MHD
behavior. The remaining 5% is hardware validation and bootloader patch
logic.

The **user-facing product** (full MHD clone with app, maps, licensing)
is ~60-65% done. The mobile app UI is 95% complete (apex-mobile, Expo/RN,
~5,400 lines across 8 screens and 20+ components) and the FFI bridge
layer is ~80% wired (35+ TypeScript API functions, full JNI/Kotlin bridge,
all screens connected to real context operations with mock fallback).
What's left is real-time data streaming, flash progress callbacks,
KWP2000 for N54, and backend/licensing.

The highest-risk remaining unknown is **whether the ECU accepts our
protocol implementation at all**. Everything is based on RE and mocks.
The first real ECU connection will either validate months of work or
reveal fundamental issues. That test should happen as soon as possible.
