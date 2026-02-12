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

## Notes

- UDS NRCs are surfaced as `CanaryError::UdsNegativeResponse`. NRC descriptions live in `apex-uds`.
- Long operations may require longer timeouts; `UdsClient::set_timeout()` is available and some flows temporarily extend timeouts for erase routines.

