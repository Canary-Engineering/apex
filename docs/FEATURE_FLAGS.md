# Feature Flags

This workspace uses Cargo feature flags to keep high-risk operations and hardware-specific code paths explicitly opt-in.

## `apex-adapter`

### `serial`

Enables the real K+DCAN/FTDI serial transport implementation.

- Without `serial`: `FtdiAdapter` is a stub that returns errors (intended for mobile FFI builds).
- With `serial`: `FtdiAdapter` uses a serial port and K+DCAN framing and performs ISO-TP segmentation/reassembly.

Build/test:

```bash
cargo test -p apex-adapter --features serial
```

## `apex-flash`

### `dangerous-bootloader-write`

Compiles the bootloader write routine:

- Enables `apex_flash::bootloader::write_bootloader(...)`
- Still not used by normal flash flows

```bash
cargo test -p apex-flash --features dangerous-bootloader-write
```

### `dangerous-unlock-ops`

Compiles the restricted unlock/re-lock style surface:

- Enables `apex_flash::dangerous::run_dangerous_op(...)` (module file is `restricted.rs`)
- Depends on `dangerous-bootloader-write`
- Requires a runtime acknowledgement phrase to execute

```bash
cargo test -p apex-flash --features dangerous-unlock-ops
```

