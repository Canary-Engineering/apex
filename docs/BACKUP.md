# Backup / Restore (`apex-backup`)

This file documents the calibration-area backup flow and restore-to-stock behavior.

> **Cross-tool reality (RE, 2026-10-14).** Neither MHD nor Bootmod3 is shown to
> back up by reading the whole flash over UDS `RequestUpload (0x35)`. BM3's
> `libgojni.so` evidences reading **DID + RAM channels + cal state**
> (`getCalState`, `/pushcalibdata`, "RAM Memory dumps complete") from the car,
> and sourcing stock/base ROM from its **licensed backend keyed to software-ID /
> VIN** (one-time full flash from the account, map locked to VIN). MHD's stock-ROM
> DB is likewise an encrypted backend blob. **Whether a BMW DME honors a `0x35`
> upload-read at all is still the top unproven hardware item** (see
> `RESEARCH_STATUS.md`: "RequestUpload probe — NOT DONE"). apex's `create_backup`
> / `create_full_backup` assume that `0x35` read works; validate it with a
> read-only probe before relying on it, and expect bootloader/program regions may
> be unreadable over OBD. Details: `dev/bootmod3/BOOTMOD3_READ_FLOW_RE.md`.

## Backup (`create_backup`)

`create_backup(uds, ecu_id, progress)` reads the calibration sector determined by the ECU memory map:

1. Determine `EcuType` and memory map:
   - Prefer ROM DB lookup (`apex_common::rom_lookup(ecu_id)`) for exact HW/SW match.
   - Otherwise fall back to engine-family defaults.
   - For MG1/MD1: reject unknown ROMs (backup is refused).
2. Select the calibration sector:
   - `map.calibration_sector()`
3. RequestUpload (0x35):
   - `DataFormatIdentifier = 0x00` (raw)
   - `AddressAndLengthFormatIdentifier = 0x44` (4-byte addr + 4-byte len)
   - Parse the positive response (`0x75`) to obtain `maxNumberOfBlockLength` and clamp the TransferData payload size to:
     - `min(map.transfer_size, ecu_max_payload)`
4. Read blocks via TransferData (0x36):
   - uses 1-based block counters, wrapping every 255 blocks
   - `UdsClient::transfer_data_read()` returns only the data payload
5. RequestTransferExit (0x37)
6. Compute CRC32 of the backup data.

Notes:

- `create_backup` does not currently enter a programming/extended session or run security access itself (it takes `&UdsClient`, not `&mut UdsClient`). If your ECU requires a specific session for upload, the caller must enter that session before calling `create_backup`.

## Full-flash backup (`create_full_backup`)

`create_full_backup(uds, ecu_id, progress)` reads the **entire flash extent**
(bootloader + program + calibration), from flash offset 0 to the end of flash:

- Uses the same RequestUpload (0x35) / TransferData (0x36) / RequestTransferExit
  (0x37) flow as `create_backup` (shared internal `read_region` helper), but the
  region is `PFLASH_BASE .. PFLASH_BASE + map.flash_size`.
- Takes the extent from the static per-ECU memory map, so it does **not** require
  the ROM to be in the ROM DB — it works on an unrecognised MG1/MD1 ROM (unlike
  `create_backup`, which needs the per-ROM `cal_start` and rejects unknown MG1/MD1).
- The protected (bootloader/program) region is only readable if the ECU grants
  the upload; on a locked ECU `RequestUpload` may be refused.

The result carries `scope = BackupScope::FullFlash`. This is a forensic / recovery
image, **not** a tune: `restore_stock` refuses a `FullFlash` backup, because writing
a full image back through the calibration flash path is unsupported and unsafe.
`create_backup` sets `scope = BackupScope::Calibration` (the serde default, so older
JSON deserializes correctly).

### CLI example

`crates/apex-adapter/examples/dump_ecu.rs` is a runnable, read-only dump tool over
ENET/HSFZ (connect → programming session → zero-seed "assume-unlocked" security
access → upload → write `.bin`). It never writes to the ECU.

```text
cargo run -p apex-adapter --example dump_ecu -- \
    <ecu-ip> --family <b58|n54|n55|s55|s58|s63|n13|b48> \
    [--full | --cal] [--out <path>] [--port <n>] [--dme-addr <hex>] [--no-unlock]

# Full dump of a B58 over the MHD/ENET Wi-Fi gateway:
cargo run -p apex-adapter --example dump_ecu -- 192.168.4.1 --family b58 --full
```

Run the `probe_mg1_seed` example first to confirm the ECU's lock state before a dump.

## Restore (`restore_stock`)

`restore_stock(uds_mut, backup, unlock_type, progress)` is a thin wrapper around the flash flow:

- constructs a `FlashConfig` with:
  - `write_type = StockMap`
  - `tune_data = backup.data`
  - `backup_verified = true`
  - `reset_after_flash = true`
- calls `apex_flash::flash_ecu(...)`

## Stock File Generation

Stock file generation lives in `apex-flash` (not `apex-backup`):

- `apex_flash::stock::generate_stock_bin(...)`
- `apex_flash::stock::generate_stock_apex(...)`
