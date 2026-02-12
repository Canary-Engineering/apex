# Limitations / Gaps

This file tracks what is intentionally stubbed or not implemented yet.

## Protocol Support

- UDS is implemented (`apex-uds`).
- KWP2000-on-CAN is modeled (`EcuType::protocol()` returns `Kwp2000` for some ECUs) but not implemented.

## Adapter Support

- `apex-adapter::ftdi` is implemented only behind feature `serial`.
- `apex-adapter::wifi` is scaffold-only (no real protocol implementation).
- `ConnectionType::Enet` and `ConnectionType::LegacyWifi` exist as modeled connection types, but there are no adapter implementations for them yet.

## ISO-TP Robustness

Current FTDI/K+DCAN ISO-TP behavior is sufficient for deterministic mock tests and basic requests but is not a full production-grade stack yet:

- TX does not currently honor block size (BS) / separation time (STmin) beyond waiting for the initial FlowControl.
- NRC `0x78` (response pending) handling is implemented in the FTDI adapter transport only, not in the generic UDS layer for all transports.

## Flash Feature Gaps

- No pre-read/verify pass during flashing (no "second pass" validation step).
- Flash recovery does not implement resume-from-last-written-block.
- Option patch pipeline exists, but all options are stubbed as `OptionPatchNotImplemented` (ROM patch DB not integrated).
- ROM database is not implemented (VIN offsets, patch addresses, routine IDs are placeholders).
- OTS signature verification/re-signing is not implemented (RSA stubs only).

## Unlock State

- Unlock requirements are modeled and enforced as caller-provided state.
- Automatic ECU unlock detection is not implemented.
- Bootloader-adjacent flows are isolated behind feature gates and runtime acknowledgement.

