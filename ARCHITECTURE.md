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
                    │  apex-backup          │
                    │  apex-metrics         │
                    │   - logging           │
                    │   - channel_import    │
                    │   - dtc_service       │
                    └──────────┬───────────┘
                               │
                    ┌──────────▼───────────┐
                    │     apex-uds          │
                    │  session, security,   │
                    │  transfer, data, dtc, │
                    │  coding, routines     │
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
    ecu_status, unlock, preflash, adaptation, sgbm, rom_db).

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

- **Bootloader** (`apex_flash::bootloader`): Read, write, and CRC-validate the bootloader sector. High-risk operation -- only for bench-unlocked ECUs.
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
- **ROM database**: `apex_lookup_rom(family, sw_version)` returns JSON with ECU type and memory map; `apex_rom_count()` for total entries.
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

## Error and progress

- **Errors:** All crates use `CanaryError` (or crate-specific error) from **apex-common**. Variants distinguish transport failures, UDS NRCs, invalid tune, missing backup, etc.
- **Progress:** Long operations take an optional `ProgressCallback`. The app receives `ProgressEvent` (phase, step, total, message) to drive progress UI.
