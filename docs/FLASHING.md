# Flashing (`apex-flash`)

This file documents the safe flashing surface (`flash_ecu`) and the surrounding modules.

## Scope

`flash_ecu` targets standard calibration flashing and full-program flashing over UDS for ECU types that support UDS.

Bootloader-adjacent operations exist, but are not part of the safe flashing surface. See `SAFETY.md` and `FEATURE_FLAGS.md`.

## API

- `apex_flash::flash_ecu(uds, config, progress) -> FlashResult`
- `FlashConfig` controls:
  - ECU identity (`ecu_id`)
  - bytes to write (`tune_data`)
  - `WriteType` (map/full/etc)
  - retries (`max_retries`)
  - optional reset
  - optional readback verification (`verify_after_flash`)
  - ROM DB gate override (`allow_unknown_rom`)
  - optional pre-flash conditions
  - optional unlock-state declaration
  - optional recovery directory

## Safe Flash Flow (Current Implementation)

The flow below is the exact ordering enforced by integration tests using a scripted transport.

1. Pre-flight:
   - Reject if `backup_verified == false`.
   - Determine `EcuType` and memory map:
     - Prefer ROM DB lookup (`apex_common::rom_lookup(ecu_id)`) for exact HW/SW match.
     - Otherwise fall back to engine-family defaults.
     - For MG1/MD1: reject unknown ROMs unless `allow_unknown_rom == true`.
   - Compute a write plan from the selected `WriteType`.
   - Reject if:
     - tune size != expected write size
     - write plan is outside flash bounds
     - write plan overlaps the bootloader sector
   - If `preflash_conditions` is provided, reject if any condition is unmet.
   - If the ECU requires a bench unlock, require `unlock_type` to be provided.
2. Recovery check (optional):
   - If a recovery directory is configured and a recovery point exists, emit a warning for interrupted sessions.
3. Session + security:
   - Enter programming session (`0x10 0x02`).
   - Perform security access (`0x27`) using the selected seed/key algorithm.
   - Current safe flash path uses programming-level access (`0x01/0x02`). A verified
     MG1 supplier-level RSA path (`0x11/0x12`) exists in `apex-uds`, but is not yet
     the default in `flash_ecu` pending BTLD-ID sourcing/routing.
4. Patch pipeline:
   - If `FlashConfig.options` is not empty, call `patch::apply_options(...)`.
   - Note: all options currently stub as `OptionPatchNotImplemented`.
5. Erase (if required by memory map):
   - RoutineControl StartRoutine `0x31 0x01` with routine ID `0xFF00` (erase) and `[addr, len]` parameters.
   - Timeout is extended for this call only.
6. Download/write:
   - RequestDownload `0x34` with:
     - `DataFormatIdentifier = 0x00` (raw)
     - `AddressAndLengthFormatIdentifier = 0x44` (4-byte addr + 4-byte len)
   - Parse the positive response (`0x74`) to obtain `maxNumberOfBlockLength` and clamp the TransferData payload size to:
     - `min(map.transfer_size, ecu_max_payload)`
   - For each block:
     - TransferData `0x36` with a 1-based block counter, wrapping modulo 256 (0xFF → 0x00) per ISO 14229.
     - Blocks are sent without padding; the final block may be smaller than the negotiated maximum.
     - Retries are applied per block up to `max_retries`.
   - RequestTransferExit `0x37`.
7. Verify (optional):
   - If `verify_after_flash == true`, perform RequestUpload `0x35` for the written region and compute a CRC-32 over the readback stream.
   - Fail with `ChecksumMismatch` if the readback CRC does not match what was written.
8. Reset (optional):
   - ECUReset `0x11 0x01` (hard reset) if `reset_after_flash` is true.
9. Completion:
   - Emits a final progress event and clears recovery point (if configured).

## Progress Reporting

All long operations accept an optional `ProgressCallback`. `flash_ecu` emits:

- phase changes (`Connecting`, `Erasing`, `Writing`, `Resetting`, `Complete`)
- block counters during the transfer loop

The actual strings are not a stable API; treat progress text as display-only.

## Bootloader Module

`apex_flash::bootloader` provides:

- `read_bootloader()`: read the bootloader sector (upload + transfer reads)
- `validate_bootloader()`: CRC32 of the bootloader sector
- `write_bootloader()`: feature-gated write path (high risk)

`flash_ecu` never calls the bootloader write path.

## Restricted Operations Module

A separate module exists for bootloader-adjacent flows (unlock/re-lock style ops):

- compiled only with feature `dangerous-unlock-ops`
- runtime-gated by an acknowledgement phrase
- not reachable from `flash_ecu`

This is intentionally isolated to reduce the chance of accidental invocation.

## Flash Pipeline Hardening (v0.9.4)

### Checked Arithmetic

All address arithmetic in the flash pipeline uses safe operations:

- `PFLASH_BASE + offset` → `PFLASH_BASE.checked_add(offset).ok_or(...)`
- `cal.start + cal.size` → `cal.start.checked_add(cal.size).ok_or(...)`
- `slot_size * slot_count` → `slot_size.checked_mul(slot_count).ok_or(...)`
- `program.start != cal.start + cal.size` → safe contiguity check

This prevents silent u32 wrapping that could compute an address in the
wrong flash region.

### Compression Safety

When NRV2B compression is used (MG1/MD1 ECUs):

1. Data is compressed with `apex_compress::compress()`
2. Compressed data is immediately decompressed with `decompress()`
3. Decompressed output is compared byte-for-byte with the original
4. If mismatch → flash aborts with `CanaryError::Internal`

This catches any compression bug before it reaches the ECU.

### Recovery File Integrity

- Recovery points use atomic writes: data is written to a `.tmp` file,
  then atomically renamed to the final path.
- Corrupt recovery JSON (e.g., from a crash during write) is treated as
  "no recovery point" with a `tracing::warn!`, not an error.

### Option Conflict Detection

`check_option_conflicts` detects incompatible flash option combinations:

- `BoostPerGear` + `TorquePerGear` (both write to the same XDF table)
- `Burble { level: Hard }` + `StartupRoar` (both write to Codeword Sound)

### Checksum Correction

- Bosch10 correction pointer boundary validation ensures the full 4-byte
  correction word is within the summed range (was off-by-one before).
- TC298 checksum algorithm detection uses explicit type byte matching
  instead of a fallback default.
- `fix_checksums` accepts explicit `big_endian: bool` parameter for
  correct handling of MPC5777M (big-endian) vs TC298 (little-endian).

### Write Plan Safety

- `detect_write_type` uses checked arithmetic for size comparisons
- `write_plan_for` validates contiguity with overflow-safe computation
- `pre_flash_warnings` recommends battery charger for StockEraseUnlock
  and StockKeepUnlock write types
- Empty backup data is rejected before entering the flash pipeline
