# UDS Layer (`apex-uds`)

`apex-uds` implements a UDS (ISO 14229) client on top of the `apex-transport` boundary.

## Design

- `UdsClient<T: Transport>` is generic over the transport type (static dispatch).
- `send_request()` is the single raw entry point that:
  - sends a request PDU via `Transport::send_receive`
  - detects UDS negative responses (`0x7F <SID> <NRC>`) and returns `CanaryError::UdsNegativeResponse`
- Higher-level helpers build correctly-framed requests for common services.

NRC `0x78` "response pending" is handled at **two layers**: (1) transport adapters (WiFi, ENET, FTDI) handle it internally in `send_receive`, and (2) `UdsClient::send_request` catches any 0x78 that leaks through and polls `transport.receive()` with ISO 14229 P2* timeouts (5 s × 100 retries max). See `TRANSPORT.md` for details.

## Sessions

- `enter_session(DiagnosticSession::Programming | Extended | Default)` sends:
  - `[0x10, sub_function]`

The `UdsClient` tracks the last session requested (`current_session()`), but it does not verify ECU state beyond request success.

## Security Access (0x27)

`security_access(level, key_derivation)` performs:

1. Request seed: `[0x27, request_seed_sub]`
2. Derive key from the seed bytes using `KeyDerivation`
3. Send key: `[0x27, send_key_sub, key...]`

Seed length is determined by the selected algorithm (`key_derivation.algorithm().seed_length()`).

Some derivations can add request payload bytes via `KeyDerivation::request_seed_payload()`.
Example: MG1 supplier-level (`0x11/0x12`) appends a 4-byte tester ID, so the seed request is:

- `[0x27, 0x11, tester_id[0], tester_id[1], tester_id[2], tester_id[3]]`

## Download / Upload (0x34 / 0x35)

This repo uses the ISO 14229-1 framing:

- RequestDownload:
  - `[0x34, DataFormatIdentifier, AddressAndLengthFormatIdentifier, address..., length...]`
- RequestUpload:
  - `[0x35, DataFormatIdentifier, AddressAndLengthFormatIdentifier, address..., length...]`

Choices:

- `DataFormatIdentifier`:
  - `0x00` means raw/uncompressed, no encryption.
- `AddressAndLengthFormatIdentifier`:
  - `0x44` means 4-byte address and 4-byte length.

## TransferData / TransferExit (0x36 / 0x37)

- TransferData write:
  - `[0x36, block_counter, data...]`
- TransferData read response is interpreted as:
  - `[0x76, block_counter, data...]` and `UdsClient` returns the data portion
- TransferExit:
  - `[0x37]`

Block counters are caller-controlled. Higher-level flows in `apex-flash` and `apex-backup` use 1-based counters that wrap modulo 256 (counter goes 1, 2, ..., 255, 0, 1, ...) per ISO 14229.

## Data Identifiers (0x22 / 0x2E)

- ReadDataByIdentifier:
  - Request: `[0x22, DID_hi, DID_lo]`
  - Positive response: `[0x62, DID_hi, DID_lo, payload...]`
  - `UdsClient::read_data_by_identifier()` returns `payload...`
- WriteDataByIdentifier:
  - Request: `[0x2E, DID_hi, DID_lo, payload...]`
  - Positive response: `[0x6E, DID_hi, DID_lo]`

## DTC Services (0x19 / 0x14)

`UdsClient` provides thin wrappers:

- ReadDTCInformation (0x19)
- ClearDiagnosticInformation (0x14) with group `0xFFFFFF` to clear all

Parsing is implemented in `apex-uds::dtc`.

## Routines (0x31)

`start_routine(routine_id, params)` sends:

- `[0x31, 0x01, routine_id_hi, routine_id_lo, params...]`

Stop and request-results helpers exist as well.

Routine IDs are ECU/ROM specific. The memory map currently provides some BMW-oriented placeholders via `apex_common::ecu_type::routines`.

## Tester Present (0x3E)

- `tester_present()` sends `[0x3E, 0x00]` and expects a response.
- `tester_present_silent()` sends `[0x3E, 0x80]` via `Transport::send()` (no response).

## ECU Reset (0x11)

`ecu_reset(reset_type)` sends `[0x11, sub_function]`.

If the ECU resets immediately and the request times out, the timeout is treated as success.
`current_session` is only reset to Default on success or timeout, NOT on NRC errors
(which indicate the ECU did not actually reset).

## Memory Services (0x23 / 0x3D)

- **ReadMemoryByAddress (0x23)**: `read_memory(addr, size)` reads ECU RAM. Validates
  response SID (0x63), rejects address 0x00000000, and verifies data length matches
  the requested size. Rejects size=0 requests.
- **WriteMemoryByAddress (0x3D)**: `write_memory(addr, data)` writes ECU RAM. Validates
  response SID (0x7D), rejects address 0x00000000 and empty data, and verifies the
  echoed address matches.

## IO Control (0x2F)

`io_return_control(did, control, data)` for actuator overrides. Validates response
SID (0x6F).

## UDS Hardening (v0.9.4)

The UDS layer received comprehensive validation hardening in the v0.9.4 audit:

### Response Validation

Every UDS response is now validated for:
- **Correct response SID** (positive SID = request SID + 0x40) on 12 service methods
- **Echoed sub-function** on `enter_session` and `security_access`
- **Echoed DID** on `read_data_by_identifier`
- **Echoed block counter** on `transfer_data_write` and `transfer_data_read`
- **Echoed address** on `write_memory`
- **Minimum response length** on all services

### NRC Handling

- **NRC 0x78 (ResponsePending)**: Retry cap of 200 (was unlimited). Polls with
  ISO 14229 P2* timeout (5s).
- **NRC 0x21 (BusyRepeatRequest)**: Retries 3× with 100ms delays. If the final
  retry returns NRC 0x78, correctly chains into the pending handler.
- **Zero-seed detection**: If the ECU returns an all-zero seed in SecurityAccess,
  it is already unlocked — key derivation is skipped.

### Input Validation

- `clear_diagnostic_information` rejects `group_of_dtc > 0xFF_FFFF`
- `switch_active_map` / `write_active_map_slot` reject slot=0
- `read_memory` rejects size=0
- `parse_transfer_max_block_len` rejects excessive `len_bytes`

### CommonDid Corrections

- `SoftwareVersion` corrected from 0xF195 to 0xF189
- `CalibrationId` corrected from 0xF197 to 0xF194
