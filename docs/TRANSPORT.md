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

### ENET / HSFZ (`apex-adapter::enet`)

BMW F/G-series tooling commonly uses an ENET cable (Ethernet-to-OBD). In this mode
diagnostic PDUs are carried over a TCP socket (commonly port `6801`) using an
HSFZ-style framing header (length/type/src/dst).

This repo provides `apex_adapter::enet::EnetAdapter` which implements
`apex_transport::Transport` over TCP.

Notes:

- You must know (or determine) the ECU logical destination address (`dst`) for
  the module you want to talk to. The adapter defaults to `dst=0x10` as a
  placeholder; set it explicitly via `with_logical_addrs(...)`.
- NRC `0x78` (response pending) handling is implemented at the adapter boundary,
  similar to the FTDI transport.

To help determine `dst`, a small read-only scanner example exists:

```bash
cargo run -p apex-adapter --example enet_scan -- 169.254.1.1 6801 0xF4
APEX_ENET_SCAN_ALL=1 cargo run -p apex-adapter --example enet_scan -- 169.254.1.1
```

### WiFi (`apex-adapter::wifi`)

Implements **HSFZ over TCP** (same framing as `apex-adapter::enet`, but with a WiFi
link). Default target is `192.168.4.1:6801`.

Notes:

- You must know (or determine) the ECU logical destination address (`dst`) for
  the module you want to talk to. The adapter defaults to `dst=0x10` as a
  placeholder; set it explicitly via `with_logical_addrs(...)`.
- NRC `0x78` (response pending) handling is implemented at the adapter boundary,
  similar to the FTDI and ENET transports.

If you're connected to a WiFi adapter AP and want to quickly determine what it exposes (ENET/HSFZ vs DoIP vs "something else"), a small port probe example exists:

```bash
cargo run -p apex-adapter --example mhd_wifi_probe -- 192.168.4.1
```

Notes:

- If `tcp/6801` is open, try `enet_scan` against that same IP/port (many WiFi adapters expose ENET/HSFZ).
- If `tcp/13400` is open, you likely need DoIP (not implemented yet in this repo).

## ISO-TP Helpers (`apex-adapter::isotp`)

The `isotp` module contains:

- encoding helpers (single frame, first frame, consecutive frame)
- K+DCAN pack/unpack helpers
- response frame parsing

Unit tests validate frame-level formatting and round-trips.
