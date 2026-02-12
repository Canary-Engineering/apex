# Transport Layer (`apex-transport` / `apex-adapter`)

This workspace separates "how bytes get to the ECU" from "what bytes mean":

- `apex-transport`: defines the `Transport` trait (adapter boundary)
- `apex-adapter`: provides concrete adapter implementations
- `apex-uds`: builds UDS PDUs on top of a `Transport`

## `Transport` Trait

The `Transport` trait is the only requirement for using the UDS/flash/backup/metrics stacks.

Methods:

- `discover()`: find adapters (USB/network scanning)
- `connect()` / `disconnect()`: open/close the underlying connection
- `send_receive(request, timeout)`: send a diagnostic PDU and wait for a response
- `send(request)`: send without waiting for a response (silent keepalive, reset, etc.)

### Dyn Compatibility

Because the trait uses `async fn`, it is not dyn-compatible. Use generics, or wrap runtime-selected adapters in an enum and implement `Transport` for the enum.

## Adapters

### FTDI / K+DCAN (`apex-adapter::ftdi`)

Behavior depends on Cargo feature `serial`:

- Without `serial`: stub (returns errors). Intended for mobile builds where the app provides an FFI adapter implementation.
- With `serial`: real serial-port implementation.

Implementation notes:

- Uses a K+DCAN framing format (CAN ID + DLC + 8 bytes).
- Implements basic ISO-TP segmentation/reassembly for multi-frame PDUs.
- For multi-frame responses, the receiver sends an ISO-TP FlowControl frame before reading Consecutive Frames.
- Handles NRC `0x78` "response pending" in `send_receive()` by reading until a final response is received.

Known limitations are tracked in `LIMITATIONS.md` (BS/STmin handling, etc.).

### WiFi (`apex-adapter::wifi`)

Currently scaffold-only:

- `connect()` / `send_receive()` / `send()` return a "not implemented" error.

The intention is to implement the actual adapter protocol after reverse engineering, or to keep the on-wire implementation in the app and provide an FFI `Transport`.

## ISO-TP Helpers (`apex-adapter::isotp`)

The `isotp` module contains:

- encoding helpers (single frame, first frame, consecutive frame)
- K+DCAN pack/unpack helpers
- response frame parsing

Unit tests validate frame-level formatting and round-trips.

