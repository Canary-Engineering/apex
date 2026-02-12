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

    All crates depend on apex-common (types, errors, progress,
    ecu_status, unlock, preflash, adaptation).

    apex-test-utils provides MockTransport and fixtures for testing.
```

---

## Flash flow

1. **App** calls `apex_flash::flash_ecu(uds, config, progress)`.
2. **apex-flash** validates pre-flash conditions (`apex_common::preflash`), checks `config.backup_verified`, and verifies tune size matches the ECU calibration sector.
3. **apex-uds** enters programming session (`DiagnosticSession::Programming`).
4. **apex-uds** runs security access (seed request -> key derivation -> send key) using the engine-family key algorithm from **apex-common** (e.g. `Mg1KeyDerivation` for B58).
5. If `ecu_memory_map.erase_required`, **apex-flash** sends an erase command via UDS RoutineControl (0xFF02).
6. **apex-uds** runs request download (address + size), then a loop of transfer data (block counter + payload) with configurable retry on failure (`max_retries`), then request transfer exit.
7. If `config.reset_after_flash`, **apex-uds** sends an ECU hard reset (0x11).
8. Progress is reported via `ProgressCallback` to the app.

### Additional flash operations

- **Bootloader** (`apex_flash::bootloader`): Read, write, and CRC-validate the bootloader sector. High-risk operation -- only for bench-unlocked ECUs.
- **Recovery** (`apex_flash::recovery`): Session state is saved to disk during flash. If interrupted, `load_recovery_point()` returns the last known good state to resume from.
- **Stock generation** (`apex_flash::stock`): Generate clean stock BIN files or APEX containers from ECU backup data, useful for restore-to-stock workflows.

---

## Backup flow

1. **App** calls `apex_backup::create_backup(uds, ecu_id, path, progress)`.
2. **apex-backup** uses the ECU's memory map from **apex-common** to determine sectors and sizes.
3. **apex-uds** enters programming session, performs security access, then request upload + transfer read loop + transfer exit.
4. Data is written to the given path. Restore is implemented as a call to `flash_ecu` with the backup data.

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
- `connect(path)` / `disconnect()`
- `send_receive(bytes)` -- send a frame, return the response

**apex-adapter** provides implementations:

- **FTDI (K+DCAN)** -- with feature `serial`: ISO-TP over serial at 500k baud, K+DCAN framing. Without `serial`: stub for mobile FFI.
- **WiFi** -- stub for wireless OBD adapter (app supplies implementation).
- **ENET** -- `ConnectionType::Enet` for Ethernet-to-OBD (F/G-series direct TCP) -- stub, to be implemented per hardware.
- **LegacyWifi** -- `ConnectionType::LegacyWifi` for deprecated orange WiFi adapters -- stub.

Adding a new adapter: implement `Transport` in a new module; UDS, flash, and backup then work without change.

---

## Error and progress

- **Errors:** All crates use `CanaryError` (or crate-specific error) from **apex-common**. Variants distinguish transport failures, UDS NRCs, invalid tune, missing backup, etc.
- **Progress:** Long operations take an optional `ProgressCallback`. The app receives `ProgressEvent` (phase, step, total, message) to drive progress UI.
