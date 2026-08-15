# Canary Apex

![Status: PARTIALLY VALIDATED](https://img.shields.io/badge/status-partially_validated-yellow)

> [!WARNING]
> Only one configuration has actually been run against real hardware: a 2019 BMW 440i xDrive Gran Coupe (B58, MG1CS003 DME) over WiFi/HSFZ, bench-unlocked, backup + calibration-only flash. Everything outside that combination (other engines, other DME variants, KWP2000, bootloader writes, unlock/re-lock) is still only covered by the mock test suite. Flashing an ECU can brick it or leave a car unable to start. Don't run this against a car you can't afford to have towed.

**Canary Apex** is a vehicle ECU toolkit for BMW engines: flash, backup, monitor, and validate tunes.

[![License: Apache-2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)

---

## What is this?

**Canary Apex** is a Rust workspace that implements the **vehicle logistics layer** for BMW ECU communication. It sits between the physical adapter (K+DCAN cable, WiFi adapter, etc.) and your application: diagnostic protocols (UDS today; KWP2000 planned), security access, flash and backup flows, live data, and tune format handling.

- **Library only:** no UI, no licensing, no tune catalog. Your app (mobile, desktop, or CLI) depends on these crates and calls the APIs.
- **Adapter-agnostic:** implement the `Transport` trait for your hardware; all protocol and flash logic works on top.

---

## Workspace crates

| Crate | Purpose |
|-------|---------|
| **apex-common** | Shared types: `EcuType`, `EngineFamily`, `EcuMemoryMap`, ECU status codes, unlock requirements/state modeling, pre-flash conditions, adaptation types, errors, progress reporting |
| **apex-transport** | `Transport` trait: connect, send/receive raw frames; the adapter boundary (K+DCAN USB, WiFi; other connection types modeled but not implemented yet) |
| **apex-uds** | UDS (ISO 14229): session control, security access (seed/key), data/transfer/DTC, ECU coding, map switching, ECU reset, tester present |
| **apex-adapter** | Concrete transports: K+DCAN over FTDI (`serial` feature), ENET/HSFZ (TCP), WiFi/HSFZ (TCP) |
| **apex-flash** | Full flash flow: erase → download → transfer → verify; plus bootloader ops, flash recovery, stock file generation |
| **apex-backup** | ECU backup (request upload + read) and restore (calls flash) |
| **apex-metrics** | Live monitoring (DIDs), data logging sessions, channel/preset import, DTC read/clear, adaptation reset, CSV and `.canarylog` export |
| **apex-tune-format** | Tune/map binary parsing and validation; raw BIN and APEX container formats; CRC-32, VIN extraction, RSA signature stubs |
| **apex-test-utils** | Shared testing utilities: `MockTransport`, test fixtures, progress helpers |
| **apex-xdf** | TunerPro XDF parser: extracts calibration table addresses, sizes, and metadata from XDF ROM definitions |
| **apex-compress** | NRV2B (UCL) compression for MG1/MD1 OBD flash transfers; matches `libNRVcomp.so` from MHD |
| **apex-ffi** | C ABI / JNI exports for mobile and external consumers; JSON-over-FFI for complex types |

All crates depend on **apex-common**. See [ARCHITECTURE.md](ARCHITECTURE.md) for the dependency graph and data flow.

---

## Quick start

**Prerequisites:** Rust 1.75+ ([rustup](https://rustup.rs))

```bash
cargo build
cargo test
cargo doc --open   # browse API docs
```

**Using the library:** Add the crates you need to your `Cargo.toml` (e.g. `apex-flash`, `apex-uds`, `apex-adapter` with feature `serial`). Create a `Transport` (e.g. `FtdiAdapter`), wrap it in `UdsClient`, then call `apex_flash::flash_ecu` or `apex_backup::create_backup`. See each crate's `lib.rs` and docs for details.

**Universal WiFi adapter (HSFZ over TCP):** If you're targeting a common WiFi OBD adapter class that exposes BMW **HSFZ** framing over TCP, the expected link is:

- WiFi AP: connect your host to the adapter
- Adapter IP: `192.168.4.1`
- TCP port: `6801`
- Framing: BMW **HSFZ** (UDS payloads wrapped in a small header)

There are example programs in `crates/apex-adapter/examples/` to probe the adapter and read ECU ID strings:

```bash
# Probe adapter reachability + basic port sanity check
cargo run -p apex-adapter --example wifi_probe

# Scan target logical address and read ECU IDs (VIN/HW/SW DIDs)
cargo run -p apex-adapter --example wifi_read_ecu_id
```

---

## Docs

- `docs/README.md` (index)
- `ARCHITECTURE.md`
- `docs/SAFETY.md`
- `docs/FEATURE_FLAGS.md`
- `docs/LIMITATIONS.md`
- `docs/TRANSPORT.md`
- `docs/UDS.md`
- `docs/FLASHING.md`
- `docs/BACKUP.md`
- `docs/TUNE_FORMAT.md`
- `docs/METRICS.md`
- `docs/ERRORS.md`
- `docs/TESTING.md`

---

## Tune-related features (what's supported so far)

**Flash options (from RE)**
`apex-flash` defines a comprehensive set of calibration flash options derived from reverse engineering the flasher APK (`Common.dll` string table). Every `FlashOpt_*` key in the binary maps to a variant in `FlashOption`. Options are applied through a **patch pipeline** before writing: if `FlashConfig.options` is non-empty the calibration buffer is patched in place; if any option is not yet implemented for the connected ROM, the flash fails with `OptionPatchNotImplemented`. Patch addresses are ROM-specific and must come from RE or a patch database; the pipeline and per-option stubs are in place.

| Category | Options |
|----------|--------|
| **Exhaust / sound** | Burble (OEM/Softer/Soft/Med/Hard), ColdStartReduction, ExhaustFlap, StartupRoar, OpfDelete, ShutterFlaps, ShiftBrap |
| **Performance** | VmaxRemoval, BoostPerGear, TorquePerGear, CoolantTarget (Stock/Sport/Track), Air2WaterCooling, Antilag (Off/On/BurbleTune) |
| **Throttle** | LinearThrottle, ThrottleLag (Stock/NoLag), PedalMapping |
| **Idle / launch** | IdleRpm, LaunchRpm (RPM + speed + limits), RevMatch (Stock/Disabled/DSC/Eco/Sport/Sport+) |
| **Transmission** | KickdownDisable, ShiftBogFix, TcuLimiterDelete, MsaDisable |
| **Sensors / hardware** | TmapSensor, HpfpUpgrade, AftermarketIgnitionCoils, AftermarketInjectors, SingleBankFueling, OscillationFix, NxmOilPressure, AdvO2Kit, ExhaustSetup (OEM/Aftermarket) |
| **Safety / knock** | PiSafetyCoilCut, DesensitizeKnock, KnockCel, WastegateRattleFix (LessRattle/LessLag) |
| **Counter** | FlashCounterReset (Reset/Freeze) |
| **FlexFuel** | FlexFuel (Standard/CANBUS ECA, blend maps) |
| **MultiMap** | ActiveMapSlot |
| **Live / wheel** | WheelControl (mapswitch/wheel/cruise/BC), IDriveGauges, RadioOffDuringMapswitch |
| **Other** | MacSolenoid, Lpg, NoLiftShift, Aggro, EnableStandstill |

**MultiMap / map switching**
`apex-common::multimap` provides `MapSlot`, `MapSwitchRequest`, `MultiMapCapability`, and `multimap_capability(engine_family)`. Runtime map switching uses UDS RoutineControl (0x31): `UdsClient::start_routine(routine_id, params)` (e.g. one byte = active map index). Steering wheel button and cruise-control mapswitching is supported via the `WheelControl` option. Routine IDs are ROM-specific; see `apex_uds::routine::ROUTINE_ID_SET_ACTIVE_MAP` as placeholder.

**Tune file format (from RE)**
Reverse engineering the flasher APK revealed that **tune files are raw calibration BIN data**: there's no custom container header or magic bytes. A `.bin` tune file is simply the calibration region bytes (e.g. 192 KB for B58 MG1).

Validation (matching the flasher's behavior):
1. **WRONG_BINSIZE:** file size must exactly match the ECU calibration region size.
2. **WRONG_CRC:** CRC-32 (IEEE 802.3) integrity check.
3. **VIN_MISMATCH:** VIN embedded at ROM-specific offset must match the target vehicle.

Additional findings:
- **Transfer compression**: UCL NRV2B-99 (`libNRVcomp.so`) compresses data during OBD transfer; the `.bin` files on disk are NOT compressed.
- **OTS map signing**: Off-the-shelf maps have RSA signatures; custom/tuner maps do not.
- **Write types**: Full (program+cal), Long, Map (cal-only), StockMap, StockEraseUnlock, StockKeepUnlock.

Supported parse paths in `apex-tune-format`:
- **APEX container**: Our own format (magic "APEX", version, engine byte, size, CRC-32, payload). Use `parse_tune` / `build_apex_tune`.
- **Raw calibration**: Headerless `.bin` (the standard tune file format). Use `parse_tune_raw(data, engine_family)`.
- **VIN extraction/validation**: `extract_vin(cal, offset)`, `validate_vin(cal, offset, expected_vin)`.

**DTC and data**
- **Read/clear DTCs:** `apex_uds::UdsClient::read_dtc_information` and `clear_diagnostic_information`; `apex_metrics::dtc_service::read_all_dtcs` / `clear_all_dtcs` wrap them with response parsing.
- **Read/write by DID:** `read_data_by_identifier(did)` and `write_data_by_identifier(did, data)` on `UdsClient` for live data and adaptations.
- **Adaptation reset:** `apex_metrics::dtc_service::reset_adaptations` accepts an `AdaptationResetConfig` (from `apex_common::adaptation`) and writes per-adaptation DIDs for all 12 category types.
- **ECU coding:** `UdsClient::read_coding()` / `write_coding()` for reading and writing ECU configuration via DIDs.
- **ECU reset & keepalive:** `UdsClient::ecu_reset()` and `tester_present()` / `tester_present_silent()`.
- **Map switching:** `UdsClient::switch_active_map(slot)` via UDS RoutineControl.

**Additional capabilities**

- **Bootloader ops:** `apex_flash::bootloader` provides `read_bootloader()` and `validate_bootloader()` for inspection. Bootloader *writes* are intentionally feature-gated (`dangerous-bootloader-write`) and are not used by normal flash flows.
- **Dangerous unlock/re-lock flows (opt-in):** `apex_flash::dangerous` provides unlock/re-lock style operations (bootloader-adjacent) behind `apex-flash` feature `dangerous-unlock-ops`. These flows require an explicit runtime acknowledgement and are not part of the safe flashing surface.
- **Flash recovery:** `apex_flash::recovery` saves/loads session state so interrupted flashes can be resumed.
- **Stock file generation:** `apex_flash::stock` generates clean stock BIN or APEX files from ECU backups.
- **Channel/preset import:** `apex_metrics::channel_import` loads custom monitoring channel definitions and tuner logging presets.
- **Pre-flash conditions:** `apex_common::preflash` provides 12 safety checks (battery voltage, ignition, immobilizer, etc.) validated before flashing.
- **Unlock requirements/state:** `apex_common::unlock` models unlock requirements per ECU type and carries caller-provided unlock state. Automatic unlock detection is not implemented in this workspace yet.

---

## B58 Gen1 (MG1) flash readiness

Confirmed working on a bench-unlocked 2019 440i xDrive Gran Coupe (B58, MG1CS003, WiFi/HSFZ): backup, restore, and a calibration-only flash all completed and verified against the read-back CRC. That's one car, one ECU, one flash. It tells you the path works, not that every B58 Gen1 unit will behave the same way.

The stack is in place for **bench-unlocked** B58 Gen1 ECUs (Bosch **MG1**):

- MG1 memory map (calibration 0x810000, 192 KB, 1 KB transfer)
- **Verified** supplier-level seed/key algorithm (`0x27 0x11/0x12`) recovered from managed IL:
  - request payload includes tester ID `FF FF FF FF`
  - 8-byte seed
  - BTLD-major lookup (`GetL3Key`) + MD5/RSA `modPow` + 4-byte word-swap packing
  - the BTLD-major key table itself (BMW's recovered `GetL3Key` data) is **not included in this repo**; set `APEX_MG1_L3_KEY_TABLE_PATH` to your own before using this path
- Current `flash_ecu` path still uses programming-level `0x01/0x02` with CRC placeholder for MG1 until BTLD-ID sourcing + routing is fully integrated

**You must:**

- Use an ECU that is already bench-unlocked (one-time physical step).
- Use a supported transport (recommended: **WiFi/HSFZ** or **ENET/HSFZ**, both HSFZ/TCP).
- Provide an explicit unlock state to flashing code: `FlashConfig.unlock_type = Some(UnlockType::Bench)` (MG1/MD1 flashes are rejected without it).
- Keep `FlashConfig.options` empty unless you implement ROM-specific patch data (`apex-flash/src/patch.rs` currently stubs options).
- Create and verify a stock backup before first flash (the flash API enforces `backup_verified = true`).

**ROM DB gate (important safety requirement):** For high-risk ECU types (MG1/MD1), `apex-flash` and `apex-backup` now require the ECU's exact HW/SW identifiers to be present in the ROM whitelist (`apex-common` ROM DB). If your ROM is unknown, flashing/backups fail with `CanaryError::UnknownRom` by default.

- Read the ECU IDs over UDS (preferred) and use them as your ROM DB key:

  ```bash
  cargo run -p apex-adapter --example wifi_read_ecu_id
  ```

- Add the exact identifiers to `crates/apex-common/src/rom_db.rs` (engine family + `hw_part_number` + `sw_version`) and bind them to the correct `EcuType` and `EcuMemoryMap`.
- If you absolutely must proceed without a ROM DB entry, `FlashConfig.allow_unknown_rom = true` will fall back to engine-family defaults. This is higher risk and is intentionally opt-in.

**Negotiated transfer sizing:** `UdsClient::request_download` / `request_upload` parse the ECU's 0x74/0x75 response and clamp chunking to the ECU-provided max block length. Flash writes no longer pad every block to a fixed size (padding can overrun the declared download length on some ECUs).

**Verification:** Set `FlashConfig.verify_after_flash = true` to read back the written calibration area and CRC it before declaring success (supported for calibration-only writes).

If you want unlock/re-lock/bootloader install flows (as exposed by commercial apps), those are intentionally treated as **dangerous** and are behind a separate opt-in surface: `apex_flash::dangerous` (feature `dangerous-unlock-ops`).

---

## Supported engines

**B58 is the initial target.** Other families are in scope with the same pattern (memory map + key derivation per ECU type).

| Engine | ECU type | Protocol | Notes |
|--------|----------|----------|--------|
| B58 (Gen1) | MG1CS003 | UDS | Bench unlock required. Tested on a 2019 440i xDrive Gran Coupe: backup/restore/cal-only flash confirmed |
| N54 | MSD80/81 | KWP2000 | Planned (KWP2000-on-CAN not implemented yet) |
| N55, S55 | MEVD17.2 | UDS | Programming seed/key still pending hardware verification |
| S58 | MD1 | UDS | Bench unlock required, untested |
| B48 Gen2, S63, N13 | MG1 / MEVD17.2 | UDS | As per ECU type, untested |

---

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for code style, tests, and how to submit changes.

---

## Disclaimer

This software is for **educational and research purposes**. Modifying vehicle ECU software can cause engine damage, void warranties, and violate emissions regulations. Use at your own risk. The authors are not liable for any damage to vehicles, ECUs, or other property.

---

## License

[Apache License, Version 2.0](LICENSE).
