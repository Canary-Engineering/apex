# Errors (`CanaryError`)

All crates in this workspace use `apex_common::CanaryError` as the primary error type.

## Categories

### Transport Errors

- `AdapterNotFound`: discovery failed or no adapter available
- `ConnectionLost`: transport disconnected mid-operation
- `Timeout`: no response within the configured timeout

Recommended handling:

- prompt the user to check cable/WiFi, ignition state, and retry
- for timeouts during ECU reset, the UDS layer treats reset timeouts as success

### UDS / Protocol Errors

- `UdsNegativeResponse { service, nrc, description }`:
  - ECU rejected a request with a negative response code (NRC)
  - caller UX should show the description and the operation context

### Flash Errors

- `NoBackupExists`: the safe flash contract requires a stock backup
- `FlashWriteRejected`: the flow refused to proceed (safety guardrail or ECU refusal)
- `FlashInterrupted`: an operation failed mid-write (treat as high risk; recovery may be required)
- `ChecksumMismatch`: CRC mismatch when comparing expected vs actual
- `OptionPatchNotImplemented`: caller requested a flash option that has no ROM patch implementation

### Tune Format Errors

- `InvalidTuneFile`: wrong size, malformed container, etc.
- `TuneEcuMismatch`: tune targets different engine/ROM than the ECU

### Backup / Read Errors

- `BackupReadFailed`: read failed at an address

### Metrics / Logging Errors

- `ChannelNotAvailable`: requested monitoring channel not supported for the ROM

### Generic

- `Io`: underlying I/O error
- `Internal`: unexpected state; should be reported with as much context as possible

### ROM / Identity Errors

- `UnknownRom`: ECU SW version not found in the ROM database (safety gate for MG1/MD1)
- `SubVariantMismatch`: SGBM sub-variant doesn't match the resolved ECU type

### Arithmetic / Overflow Errors

- `Internal` with descriptive message: address arithmetic overflow in flash path
  (all `PFLASH_BASE + offset` computations use `checked_add`)

## Error Handling Principles (v0.9.4)

After 5 rounds of security auditing, the following principles are enforced:

1. **No silent swallowing**: Every `Result` must be propagated or explicitly logged.
   `tracing::warn!` is used for non-fatal errors (e.g., disconnect failure in
   `apex_destroy_session`, trace file write failures).

2. **No panics in library code**: All `.unwrap()` and `.expect()` removed from
   non-test code. FFI boundaries use `ffi_catch!` / `jni_catch!` macros.

3. **Distinct error types for every failure mode**: Transport errors return
   `ConnectionLost` (not `Internal`) to trigger reconnection UX. Invalid UDS
   responses return descriptive errors including the expected vs actual values.

4. **Overflow errors are explicit**: Address arithmetic overflow returns
   `CanaryError::Internal` with context (e.g., "PFLASH_BASE overflow with
   offset 0xNNNNNNNN") rather than silently wrapping.

5. **Per-thread FFI errors**: `LAST_ERROR` uses `thread_local!` so concurrent
   JNI calls don't clobber each other's error state.

## Notes

- UDS NRCs are surfaced as `CanaryError::UdsNegativeResponse`. NRC descriptions live in `apex-uds`.
- Long operations may require longer timeouts; `UdsClient::set_timeout()` is available and some flows temporarily extend timeouts for erase routines.

