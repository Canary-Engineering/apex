# Limitations / Gaps

This file tracks what is intentionally stubbed or not implemented yet.

## Protocol Support

- UDS is implemented (`apex-uds`).
- KWP2000-on-CAN is modeled (`EcuType::protocol()` returns `Kwp2000` for some ECUs) but not implemented.

## Adapter Support

- `apex-adapter::ftdi` is implemented only behind feature `serial`.
- `apex-adapter::enet` is implemented (HSFZ over TCP).
- `apex-adapter::wifi` is implemented for the common MHD-style WiFi adapter class (HSFZ over TCP to `192.168.4.1:6801`).
- `ConnectionType::LegacyWifi` exists as a modeled connection type, but there is no adapter implementation for it yet.

## ISO-TP Robustness

Current FTDI/K+DCAN ISO-TP behavior is sufficient for deterministic mock tests and basic requests but is not a full production-grade stack yet:

- TX honors FlowControl block size (BS) and separation time (STmin), but the ISO-TP stack is still minimal and has not been validated across a wide range of adapters/ECUs.
- NRC `0x78` (response pending) handling is implemented in the FTDI, ENET, and WiFi adapter transports, but not in the generic UDS layer for all transports.

## Flash Feature Gaps

- Optional post-flash readback CRC verification exists (`FlashConfig.verify_after_flash`). ECU-side integrity routine parity is not implemented.
- No partial resume logic exists if verification fails (or if the flash is interrupted).
- Flash recovery does not implement resume-from-last-written-block.
- Option patch pipeline exists, but all options are stubbed as `OptionPatchNotImplemented` (ROM patch DB not integrated).
- ROM DB whitelist exists (`apex-common`), but it currently contains only TEST-only entries and must be populated from real ECU ID reads (HW/SW strings). MG1/MD1 ops refuse unknown ROMs by default.
- OTS signature verification/re-signing is not implemented (RSA stubs only).

## Unlock State

- Unlock requirements are modeled and enforced as caller-provided state.
- Automatic ECU unlock detection is not implemented.
- Bootloader-adjacent flows are isolated behind feature gates and runtime acknowledgement.
