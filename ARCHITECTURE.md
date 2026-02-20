# Canary Apex architecture

This document describes how the crates fit together and how data flows for flash, backup, and monitoring.

---

## Crate dependency graph

```
                    ┌──────────────────────┐
                    │   Your app (UI/CLI)   │
                    └──────────┬───────────┘
                               │
                    ┌──────────▼───────────┐
                    │  apex-flash           │────► apex-tune-format
                    │   - bootloader        │
                    │   - recovery          │
                    │   - stock             │
                    │   - post_flash        │
                    │   - multimap_compose  │
                    │  apex-backup          │
                    │  apex-metrics         │
                    │   - logging           │
                    │   - channel_import    │
                    │   - dtc_service       │
                    │   - code_history      │
                    │   - units             │
                    └──────────┬───────────┘
                               │
                    ┌──────────▼───────────┐
                    │     apex-uds          │
                    │  session, security,   │
                    │  transfer, data, dtc, │
                    │  coding, routines,    │
                    │  identify, memory,    │
                    │  io_control,          │
                    │  live_adjust, kwp2000 │
                    └──────────┬───────────┘
                               │
                    ┌──────────▼───────────┐
                    │  apex-transport       │   (trait only)
                    └──────────┬───────────┘
                               │ implements
                    ┌──────────▼───────────┐
                    │  apex-adapter         │
                    │  ftdi / wifi / enet   │
                    └──────────────────────┘

    apex-compress provides NRV2B compression for MG1/MD1 flash transfers.
    apex-xdf parses TunerPro XDF files for calibration table addresses.
    apex-ffi provides C ABI / JNI exports for mobile and external consumers.

    All crates depend on apex-common (types, errors, progress,
    ecu_status, ecu_type, checksum, unlock, btld, preflash, adaptation,
    sgbm, rom_db, menu, multimap, vehicle_db, antilag).

    apex-test-utils provides MockTransport and fixtures for testing.
```

---

## Flash flow

1. **App** calls `apex_flash::flash_ecu(uds, config, progress)`.
2. **apex-flash** validates pre-flash conditions (`apex_common::preflash`), checks `config.backup_verified`, and verifies tune size matches the ECU calibration sector.
3. **apex-uds** enters programming session (`DiagnosticSession::Programming`).
4. **apex-flash** selects a key-derivation implementation based on `EngineFamily` and calls `UdsClient::security_access(...)` (seed request -> key derivation -> send key).
5. If `ecu_memory_map.erase_required`, **apex-flash** sends an erase command via UDS RoutineControl (0xFF00) with address+length parameters.
6. **apex-uds** runs request download (address + size), then a loop of transfer data (block counter + payload) with configurable retry on failure (`max_retries`), then request transfer exit.
7. If `config.reset_after_flash`, **apex-uds** sends an ECU hard reset (0x11).
8. Progress is reported via `ProgressCallback` to the app.

### Pre-flash SGBM validation

If `FlashConfig::stock_backup_firmware` is provided, the flash pipeline parses BMW SGBM block headers from the backup to detect the ECU sub-variant (e.g. MG1CS003 vs MG1CS024). If the detected sub-variant's parent ECU type does not match the resolved ECU type, the flash is rejected to prevent cross-architecture writes. See `apex_common::sgbm` for the parser and `apex_common::EcuSubVariant` for the mapping.

### Protocol routing note

`apex_common::EcuType::protocol()` models whether an ECU family uses UDS or KWP2000, but the current backend stack is **UDS-only** (`apex-uds`). KWP2000-on-CAN support is not implemented yet, so any KWP-labeled ECU types are not hardware-functional today.

### Additional flash operations

- **Bootloader** (`apex_flash::bootloader`): Read, write, and CRC-validate the bootloader sector. Multi-tool unlock detection (`detect_unlock`) uses two independent methods: (1) marker scanning at verified offsets within the 0x100-0x1FF reserved zone (confirmed zeroed across 11 stock bootloader binaries), and (2) RSA verification routine patch detection at ~0x4900 in the code section (from BM3 `fl5777.isPatched` RE). Detects MHD+, MHD basic, BM3, 1769, erased flash, virgin ECU, and NOP'd-RSA-without-marker states. High-risk operation -- only for bench-unlocked ECUs.
- **BTLD classification** (`apex_common::btld`): Parses DID 0xF180 bootloader version strings (e.g., `BTLD-000.001.030`), classifies against 22 known bootloader versions across Gen 1 SPC and Gen 2 Aurix, determines Security Wave (1/2/3) and unlock requirement. Boot control version thresholds detect Wave 3 (newest security).
- **Recovery** (`apex_flash::recovery`): Session state is saved to disk during flash. If interrupted, `load_recovery_point()` returns the last known good state to resume from.
- **Stock generation** (`apex_flash::stock`): Generate clean stock BIN files or APEX containers from ECU backup data, useful for restore-to-stock workflows.

---

## Backup flow

1. **App** calls `apex_backup::create_backup(uds, ecu_id, progress)`.
2. **apex-backup** uses the ECU's memory map from **apex-common** to determine sectors and sizes.
3. **apex-uds** performs request upload + transfer read loop + transfer exit.
4. Restore is implemented as a call to `flash_ecu` with the backup data.

---

## Monitoring flow

1. **App** configures channels (DIDs) and calls into **apex-metrics** to read data. Custom channels can be loaded via `channel_import::import_preset()` or `import_user_channels()`.
2. **apex-metrics** `LoggingSession` manages the session lifecycle (start/pause/resume/stop) and polls channels via `UdsClient::read_data_by_identifier` (0x22), decoding raw values with scale/offset.
3. Results can be streamed to the UI or exported via `export_csv()` or `.canarylog` format.

### DTC and adaptation services

- **DTC read/clear:** `dtc_service::read_all_dtcs()` / `clear_all_dtcs()` wrap UDS DTC services.
- **Adaptation reset:** `dtc_service::reset_adaptations()` iterates all 12 `AdaptationType` variants and writes per-adaptation reset DIDs.
- **ECU coding:** `UdsClient::read_coding()` / `write_coding()` for reading and writing ECU configuration.

### Map switching

- `UdsClient::switch_active_map(slot)` sends a RoutineControl (0x31) with the target map index.
- `MultiMapCapability` (from `apex_common::multimap`) describes per-family slot counts and whether steering wheel control is supported.

### MHD+ menu system

The MHD+ steering wheel menu system provides a 3-page interface for runtime ECU configuration:

- **Menu state machine:** The menu FSM lives in `apex-common::menu` as a pure state machine. It defines `MenuPage`, `MenuState`, `MenuEvent`, `CelBlinkPattern`, and `ExhaustFlapMode` types for modeling the menu navigation and selection flow.
- **UDS memory services:** `apex-uds` now supports ReadMemoryByAddress (0x23), WriteMemoryByAddress (0x3D), and InputOutputControlByIdentifier (0x2F) for runtime ECU RAM access and actuator overrides. These services are exposed via the `apex-uds::memory` and `apex-uds::io_control` modules.
- **MapSwitchBase template:** `apex-flash::mapswitch_base` handles loading the MapSwitchBase template for the MHD+ calibration extension region. This template provides the overlay structure needed for menu-driven map switching.
- **FFI orchestration:** The closed app orchestrates the menu via `apex-ffi` menu exports (`apex_menu_enter`, `apex_menu_next_page`, `apex_menu_select_up`, `apex_menu_select_down`, `apex_menu_confirm`, `apex_menu_cel_pattern`, `apex_menu_rpm_for_selection`).
- **Map slot counts:** `MultiMapCapability` from `apex-common::multimap` still provides map slot counts per ECU family, which the menu system uses to validate map selection ranges.

### Post-flash sequence

`flash_ecu` now saves ECU coding data before entering the programming session and, after a successful transfer, runs `post_flash::post_flash_sequence`:

1. Switch ECU back to default diagnostic session.
2. Clear all DTCs (group 0xFFFFFF).
3. Restore the previously saved ECU coding data.

`post_flash::verify_connection()` reads DID 0xF186 as a quick liveness check before starting a flash.

---

## Diagnostics

`apex-metrics::dtc_service::read_dme_info()` returns a [`DmeInfo`](crates/apex-metrics/src/dtc_service.rs) aggregate containing:

- VIN, SW version, factory SW version, HW part number (from `apex-uds::identify`)
- Battery voltage (DID 0xDD5C, 2-byte BE, ×0.1 V)
- Flash counter (DID 0x2504, 2-byte BE reprogramming count)
- OBD-II readiness monitor status (DID 0xF40B)
- Stored DTCs with status bytes

---

## Live adjustments executor

`apex-uds::live_adjust` bridges the MHD+ menu FSM (from `apex-common::menu`) to real UDS commands:

- **`LiveAdjustAddressMap`** — configurable per-ROM addresses for active map slot, exhaust flap override, ethanol content, CEL/MIL IO control, and tach needle IO control.
- **`execute_menu_transition()`** — compares old/new `MenuState` and sends UDS writes for map switching, exhaust flap, and CEL/tach needle overrides.
- **`app_switch_map()`** — phone-triggered map switch (no steering wheel menu involved); exposed via FFI as `apex_switch_map`.
- **`read_live_state()`** — reads current map slot, exhaust flap mode, and ethanol content from ECU RAM.

---

## Channel enhancements

- **`ChannelReadMethod`** — each channel can be read via standard UDS DID (0x22) or via `ReadMemoryByAddress` (0x23) for MHD+ runtime RAM values.
- **`AlertThresholds`** — per-channel min/max values; the app fires a gauge alert when exceeded.
- **Unit conversion system** — `apex-metrics::units` provides conversions for pressure (PSI/BAR/kPa), temperature (°C/°F), and speed (km/h/mph).
- **Peak hold tracking** — `MonitorConfig::peak_hold_ms` controls how long the peak indicator stays on-screen.
- **Auto-logging trigger** — `MonitorConfig::auto_start_pedal_threshold` + `auto_start_channel_id` start logging when accelerator pedal exceeds a threshold.

---

## MultiMap composition

- `apex-flash::multimap_compose`: `compose_multimap()` overlays per-slot calibration data onto a base calibration binary. Validates slot size consistency and calibration sector bounds.
- OTS (off-the-shelf) maps are standard `.bin` calibration files with no special format — they flash identically to custom tunes. Catalog/selection logic belongs in the app layer, not this core library.

---

## Vehicle database

`apex-common::vehicle_db` provides a static list of 14+ supported BMW vehicles mapping chassis code, model name, production years, and engine family. Helpers: `supported_vehicles()`, `vehicles_for_engine()`, `is_chassis_supported()`.

---

## Code history

`apex-metrics::code_history` provides persistent DTC storage across sessions. `CodeHistory::record_dtcs()` upserts entries by DTC code, tracking first-seen, last-seen, occurrence count, and status. JSON serialization for storage.

---

## Write type detection

`apex-flash::detect_write_type()` determines the appropriate `WriteType` (Map, Long, Full) by comparing tune data length against the ECU memory map sector sizes. `pre_flash_warnings()` returns estimated duration, user instructions, and whether a battery charger is recommended based on write type.

---

## KWP2000

`apex-uds::kwp2000` provides a stub module for N54 (MSD80/MSD81) support:

- **Protocol constants** — all KWP2000 service IDs (0x10, 0x27, 0x34, 0x36, 0x37, etc.).
- **Session types** — `Kwp2000Session` with Standard (0x81), Programming (0x85), Extended (0x89), Development (0x86).
- **NRC codes** — KWP2000-specific negative response codes.
- **MSD80 constants** — flash base address, cal start, cal size, security level.
- **`Kwp2000Client<T>`** — placeholder client struct; protocol implementation is pending.

---

## Transport abstraction

The **apex-transport** crate defines only the `Transport` trait:

- `discover()` -- list available adapters
- `connect()` / `disconnect()`
- `send_receive(bytes)` -- send a frame, return the response
- `send(bytes)` -- send without waiting for a response

**apex-adapter** provides implementations:

- **WiFi** -- HSFZ-over-TCP to the MHD WiFi adapter at `192.168.4.1:6801`. Full implementation with NRC 0x78 handling and configurable logical addresses.
- **ENET** -- Same HSFZ framing as WiFi, for Ethernet-to-OBD (F/G-series direct TCP).
- **FTDI (K+DCAN)** -- with feature `serial`: ISO-TP over serial at 500k baud, K+DCAN framing. Without `serial`: stub for mobile FFI (app supplies raw bytes).

Adding a new adapter: implement `Transport` in a new module; UDS, flash, and backup then work without change.

---

## FFI / Mobile bridge

The **apex-ffi** crate provides `extern "C"` functions for cross-language consumption:

- **Session lifecycle**: `apex_create_session` / `apex_free_session` — manages a tokio runtime + session state.
- **Adapter connection**: `apex_connect_adapter(addr, port)` / `apex_disconnect_adapter` / `apex_is_connected`.
- **ECU operations**: `apex_load_xdf`, `apex_set_engine_family`, `apex_get_ecu_info`, `apex_get_flash_options`, `apex_apply_flash_options`.
- **ROM database**: `apex_lookup_rom(family, sw_version)` returns JSON with ECU type, memory map, and `cal_start`; `apex_rom_count()` for total entries.
- **DME / DTC**: `apex_read_dme_info`, `apex_read_dtcs`, `apex_clear_dtcs`.
- **Adaptations**: `apex_reset_adaptation`, `apex_reset_all_adaptations`.
- **Backup / Flash**: `apex_create_backup(output_path)`, `apex_flash_to_stock`, `apex_start_flash(tune_path, write_type, options_json)`. Session stores `last_backup_path` for restore.
- **Option descriptors**: `apex_get_option_descriptors`, `apex_get_options_by_category` (engine family, is_manual, is_multimap).
- **Validation**: `apex_validate_flash_options`, `apex_check_pre_flash_conditions`, `apex_get_pre_flash_warnings`.
- **Vehicles**: `apex_get_supported_vehicles` — static vehicle database.
- **Write type**: `apex_detect_write_type(session, tune_data, len)` and `apex_detect_write_type_by_size(session, tune_len)` for mobile.
- **Logging** (stub): `apex_get_available_channels`, `apex_start_logging`, `apex_stop_logging`, `apex_export_log` — return "not yet implemented".
- **Compression**: `apex_compress_nrv2b` / `apex_free_compressed`.
- **Error handling**: Thread-local `LAST_ERROR` with `apex_get_last_error()`.

On Android, `jni_bridge.rs` (compiled only for `target_os = "android"`) maps each function to JNI entry points matching the Kotlin `ApexCoreBridge` class. The mobile app loads `libapex_ffi.so` via `System.loadLibrary`.

**Stack**: Rust FFI → JNI → Kotlin `ApexCoreBridge` → Expo Module `ApexCoreModule` → TypeScript API (`expo-apex-core/src/index.ts`) → React Context (`ApexContext.tsx`).

---

## ROM database

**apex-common::rom_db** contains 96 real ROM definitions + 4 test entries:

| Platform | ECU Type | Count | Flash Extent |
|----------|----------|-------|-------------|
| B58 Gen1 | MG1CS003 | 9 | 9.06 MB (0x910000) |
| B58 Gen2 | MG1CS024 | 45 | 28.25 MB (0x1C40000) |
| N55/S55/N13 | MEVD17.2 | 13 | 12.25 MB (0xC40000) |
| S63 old | MEVD17.2.8 | 2 | 12.25 MB (0xC40000) |
| S63 new | MG1CS201 | 12 | 9.06 MB (0x910000) |
| S58 | MD1 | 11 | 30.38 MB (0x1E60000) |
| N54 | MSD80/81 | 4 | 8.06 MB (0x810000) |

Each entry maps an ECU software version (from UDS DID F189) to its `EcuType`, `EcuMemoryMap`, and flash parameters. SW version strings are sourced from XDF filenames; memory maps from MHD reverse engineering.

---

## NRV2B compression

MG1/MD1 ECUs (TC298/AURIX) support NRV2B-compressed flash transfers. The **apex-compress** crate implements UCL NRV2B-99 compression/decompression. The **apex-flash** pipeline automatically compresses tune data for supported ECU types before `RequestDownload`, passing compression flag `0x01` in the DataFormatIdentifier byte. Reduces transfer time by ~60-80%.

---

## Safety hardening

The codebase has undergone 5 rounds of systematic security auditing with ~85 fixes.
Key safety principles enforced:

### No panics in library code

- Zero `.unwrap()` or `.expect()` calls in non-test library code.
- All `debug_assert!` on safety-critical invariants replaced with runtime checks.
- FFI boundary protected by `ffi_catch!` (C ABI) and `jni_catch!` (JNI) macros
  that catch panics before they cross language boundaries (which is UB).

### Checked arithmetic everywhere on the flash path

- All `PFLASH_BASE + offset` address arithmetic uses `checked_add`.
- Write plan sizing, sector contiguity, and calibration extent computations
  use `checked_add`/`checked_sub`/`checked_mul` with error propagation.
- XDF table sizes, compression lengths, and container format sizes are
  overflow-safe on both 32-bit and 64-bit targets.

### UDS protocol defense-in-depth

- Every UDS response is validated: correct SID, echoed sub-function,
  echoed DID, echoed block counter, echoed address, and minimum length.
- NRC 0x78 (ResponsePending) has a retry cap of 200.
- NRC 0x21 (BusyRepeatRequest) retries 3× with 100ms delays and
  correctly chains into 0x78 handling if needed.
- Zero-seed detection short-circuits key derivation when the ECU is
  already unlocked.
- `ecu_reset` only resets client-side session state on success/timeout,
  not on NRC errors.

### Transport robustness

- HSFZ stream desynchronization detection: any partial frame read marks
  the connection as broken before returning an error.
- ISO-TP reassembly bounded to 4095 bytes with a 30-second aggregate
  deadline. Invalid DLC marks the serial stream as broken.
- `is_connected()` fast-fail check at the top of `send_receive`/`send`.
- TCP connect timeout of 5 seconds (not OS default ~75s).
- FlowControl Wait frame limit of 1000.
- AtomicBool with Acquire/Release ordering for the connected flag.

### FFI safety

- All 50+ JNI functions wrapped in `jni_catch!` with correct return
  defaults (−1 for error-convention functions, 0/null for handle/pointer).
- `AdapterGuard` RAII struct ensures the UDS adapter is restored to the
  session on all exit paths (normal, early return, panic).
- Per-thread `LAST_ERROR` via `thread_local!` eliminates cross-thread
  error clobbering.
- Interior NUL bytes in strings return null with a diagnostic error.
- Empty path/options arguments are rejected with descriptive errors.

### Flash pipeline safety

- Compression roundtrip verification: decompress and compare after
  compressing, abort if mismatch.
- Atomic recovery file writes (write-to-temp + rename).
- Retry backoff (200ms) between TransferData write retries.
- Option conflict detection (BoostPerGear+TorquePerGear,
  Burble(Hard)+StartupRoar).
- `battery_charger_recommended` for long write types.
- Bosch10 checksum correction pointer boundary validated to ensure the
  full 4-byte word is within the summed range.

---

## Error and progress

- **Errors:** All crates use `CanaryError` (or crate-specific error) from **apex-common**. Variants distinguish transport failures, UDS NRCs, invalid tune, missing backup, etc.
- **Progress:** Long operations take an optional `ProgressCallback`. The app receives `ProgressEvent` (phase, step, total, message) to drive progress UI.
