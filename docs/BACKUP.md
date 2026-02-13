# Backup / Restore (`apex-backup`)

This file documents the calibration-area backup flow and restore-to-stock behavior.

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
