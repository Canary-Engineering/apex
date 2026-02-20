# Limitations / Gaps

This file tracks what is intentionally stubbed or not implemented yet.

Last updated: 2026-02-20 (v0.9.4)

## Protocol Support

- UDS is implemented (`apex-uds`) with comprehensive response validation (SID, sub-function echo, DID echo, block counter echo, address echo, length checks).
- KWP2000-on-CAN is modeled (`EcuType::protocol()` returns `Kwp2000` for some ECUs) but not implemented. Types and constants exist in `apex-uds::kwp2000`.

## Adapter Support

- `apex-adapter::ftdi` is implemented only behind feature `serial`.
- `apex-adapter::enet` is implemented (HSFZ over TCP) with stream desync protection.
- `apex-adapter::wifi` is implemented for a common HSFZ-over-TCP WiFi adapter class (default: `192.168.4.1:6801`) with stream desync protection.
- `ConnectionType::LegacyWifi` exists as a modeled connection type, but there is no adapter implementation for it yet.
- All adapters use `AtomicBool` for connection state with `Acquire`/`Release` ordering.

## ISO-TP Robustness

Current FTDI/K+DCAN ISO-TP behavior has been hardened (v0.9.4) but is not a full production-grade stack:

- TX honors FlowControl block size (BS) and separation time (STmin).
- Sequence number wrapping is correct (0x0F → 0x00 per ISO 15765-2).
- First frame payloads capped at 4095 bytes (12-bit PCI field limit).
- Reassembly bounded: 4095 bytes max, 30-second aggregate deadline.
- DLC validation: 0 and >8 rejected, marks connection as broken.
- FlowControl Wait limit: 1000 frames max.
- STmin reserved values (0x80–0xF0, 0xFA–0xFF) treated as 127ms per ISO 15765-2.
- NRC `0x78` (response pending) is handled at **two layers**: (1) adapters handle it internally in `send_receive`, and (2) the UDS client catches any 0x78 that leaks through and polls with P2* timeouts (capped at 200 retries).
- NRC `0x21` (BusyRepeatRequest) retries 3× with 100ms delays.

## Flash Feature Gaps

- ~~Option patch pipeline stubs~~ **Resolved in v0.6.0+**: All 46+ flash options have XDF-backed resolvers.
- ~~ROM DB contains only test entries~~ **Resolved in v0.6.0+**: 96 real ROM entries + 4 test entries.
- ~~RSA stubs only~~ **Resolved in v0.6.0**: PKCS#1 v1.5 + SHA-256 signature verification implemented.
- Optional post-flash readback CRC verification exists (`FlashConfig.verify_after_flash`). ECU-side integrity routine parity is not implemented.
- Flash recovery detects interrupted flashes and skips the erase step on resume (safe re-transfer of all blocks). Resume-from-exact-last-block (partial transfer skip) is not implemented — all blocks are re-transferred for safety.
- Recovery files now use atomic writes (temp + rename) for crash safety.
- Compression roundtrip verification is enforced for NRV2B-compressed transfers.

## Remaining Gaps

- **Hardware testing**: Zero bytes sent to a real ECU. All 556 tests use mocks.
- **KWP2000 client**: Protocol types exist but no `Kwp2000Client` implementation.
- **Bootloader patching**: Read/validate done; patch application logic not implemented.
- **MultiMap RAM addresses**: Live adjustment addresses are placeholders (0xFFFFFFFF).
- **MG1CS003 big-endian checksum auto-detection**: Requires SGBM-based detection of MPC5777M vs TC298 sub-variant. Currently relies on caller-provided `big_endian` parameter.
- **DID 0x2501 memory segmentation query**: Not yet implemented (third method for cal_start determination).

## Unlock State

- Unlock requirements are modeled and enforced as caller-provided state.
- Multi-tool unlock detection is implemented (MHD+, MHD basic, BM3, 1769, bench, erased flash, virgin ECU, RSA patch detection).
- Firmware-version-aware unlock tiers for MG1CS003 (Early/Mid/Late).
- Bootloader-adjacent flows are isolated behind feature gates and runtime acknowledgement.
