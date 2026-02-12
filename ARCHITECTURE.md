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
                    │  apex-backup          │
                    │  apex-metrics         │
                    └──────────┬───────────┘
                               │
                    ┌──────────▼───────────┐
                    │     apex-uds          │
                    │  session, security,   │
                    │  transfer, data, dtc   │
                    └──────────┬───────────┘
                               │
                    ┌──────────▼───────────┐
                    │  apex-transport       │   (trait only)
                    └──────────┬───────────┘
                               │ implements
                    ┌──────────▼───────────┐
                    │  apex-adapter         │
                    │  ftdi (K+DCAN) / wifi  │
                    └──────────────────────┘

    All crates depend on apex-common (types, errors, progress).
```

---

## Flash flow

1. **App** calls `apex_flash::flash_ecu(uds, config, progress)`.
2. **apex-flash** checks `config.backup_verified` and that tune size matches the ECU’s calibration sector.
3. **apex-uds** enters programming session (`DiagnosticSession::Programming`).
4. **apex-uds** runs security access (seed request → key derivation → send key) using the engine-family key algorithm from **apex-common** (e.g. `Mg1KeyDerivation` for B58).
5. **apex-uds** runs request download (address + size), then a loop of transfer data (block counter + payload), then request transfer exit.
6. Progress is reported via `ProgressCallback` to the app.

**Note:** An explicit **erase** (UDS RoutineControl 0xFF02) before download is not implemented; add it in the app or in apex-flash if the ECU requires it.

---

## Backup flow

1. **App** calls `apex_backup::create_backup(uds, ecu_id, path, progress)`.
2. **apex-backup** uses the ECU’s memory map from **apex-common** to determine sectors and sizes.
3. **apex-uds** enters programming session, performs security access, then request upload + transfer read loop + transfer exit.
4. Data is written to the given path. Restore is implemented as a call to `flash_ecu` with the backup data.

---

## Monitoring flow

1. **App** configures channels (DIDs) and calls into **apex-metrics** to read data.
2. **apex-metrics** uses **apex-uds** ReadDataByIdentifier (0x22) and decodes values (scale/offset).
3. Results can be streamed to the UI or written to CSV or legacy log format.

---

## Transport abstraction

The **apex-transport** crate defines only the `Transport` trait:

- `discover()` — list available adapters
- `connect(path)` / `disconnect()`
- `send_receive(bytes)` — send a frame, return the response

**apex-adapter** provides implementations:

- **FTDI (K+DCAN)** — with feature `serial`: ISO-TP over serial at 500k baud, K+DCAN framing. Without `serial`: stub for mobile FFI.
- **WiFi** — stub for wireless OBD adapter (app supplies implementation).

Adding a new adapter: implement `Transport` in a new module; UDS, flash, and backup then work without change.

---

## Error and progress

- **Errors:** All crates use `CanaryError` (or crate-specific error) from **apex-common**. Variants distinguish transport failures, UDS NRCs, invalid tune, missing backup, etc.
- **Progress:** Long operations take an optional `ProgressCallback`. The app receives `ProgressEvent` (phase, step, total, message) to drive progress UI.
