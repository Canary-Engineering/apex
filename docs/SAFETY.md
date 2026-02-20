# Safety Contract

ECU flashing is safety-critical. This workspace is designed so that the default API surface is "safe by construction" for standard calibration flashing, and anything bootloader-adjacent is isolated behind explicit opt-ins.

## Non-Negotiable Invariants

These invariants are enforced by code (not just documentation):

1. Normal flashing must never write the bootloader sector.
2. Bootloader writes are not compiled by default.
3. Bench-unlock-required ECU families must not flash unless the caller explicitly provides an unlock-state decision.

### Bootloader Protection

- `apex_flash::flash_ecu` computes a write plan from the ECU memory map and write type, then rejects any plan that overlaps the bootloader sector.
- Bootloader writes are only compiled when `apex-flash` feature `dangerous-bootloader-write` is enabled.
- Bootloader-adjacent flows (unlock/re-lock style operations) live in a separate module and are not reachable from normal flash.

### Explicit Unlock-State Requirement

Some ECU types require a one-time bench unlock before OBD flashing is safe/possible.

In `flash_ecu`, if the ECU type requires bench unlock, the caller must provide `FlashConfig.unlock_type`. This prevents accidental "try flashing anyway" behavior.

## App Responsibilities (Required For Real-World Safety)

This workspace is library-only. The calling app must enforce operational safety:

- Stable voltage (charger recommended for long operations).
- No sleep / wake lock during flash.
- Connection monitoring and abort UX.
- Ignition/engine state requirements.
- Ensuring a valid stock backup exists (and setting `backup_verified=true` only after verification).

If you already have app-side checks, pass them into `FlashConfig.preflash_conditions` so the flash flow can hard-fail before sending any ECU requests.

## Data Validation Guardrails

The flash flow rejects invalid inputs early:

- `backup_verified` must be `true` or flash fails.
- `tune_data.len()` must exactly match the computed target region size for the selected `WriteType`.
- Pre-flash conditions (if provided) must all be met.

## High-Risk Surfaces (Opt-In Only)

Some operations are inherently brick-risky because they touch protected flash regions.

This repo keeps those operations separate:

- Feature-gated at compile time (`dangerous-bootloader-write`, `dangerous-unlock-ops`).
- Runtime gated by an explicit acknowledgement phrase.
- Not called by `flash_ecu`.

See `FEATURE_FLAGS.md` and `TESTING.md` for how to compile/test these surfaces.

## Recovery Points (What They Do / Don't Do)

Recovery points are intended to help detect interrupted flashes and support future resume logic.

Current behavior:

- During flash, a recovery JSON file is periodically written (when configured via `FlashConfig.recovery_base_dir`).
- On startup, the flash flow checks for an existing interrupted session and emits a warning.
- Automatic "resume from last written block" is not implemented yet.

## Security Audit Hardening (v0.9.4)

The codebase underwent 5 rounds of systematic security auditing covering
all 12 crates, resulting in ~85 fixes across Critical, High, Medium, and
Low severity levels. The final test suite is 556 tests, 0 failures, 0
warnings. Key hardening areas:

### Checked Arithmetic

All address arithmetic on the flash path uses `checked_add`,
`checked_sub`, `checked_mul` instead of plain operators. This prevents
silent u32 wrapping in PFLASH address computation that could cause
writes to the wrong flash region.

### UDS Protocol Defense-in-Depth

Every UDS response is validated for correct SID, echoed sub-function,
echoed DID, echoed block counter, echoed address, and minimum length.
ResponsePending (NRC 0x78) has a retry cap of 200. BusyRepeatRequest
(NRC 0x21) retries 3x with delays. Zero-seed detection short-circuits
key derivation.

### Transport Stream Safety

HSFZ stream desynchronization is detected and the connection is marked
broken before returning errors. ISO-TP reassembly is bounded (4095
bytes, 30-second deadline). Invalid DLC marks the serial stream as
broken. TCP connect timeout is 5 seconds. All adapters use AtomicBool
with Acquire/Release ordering for the connected flag.

### FFI Boundary Protection

All 30 JNI functions are wrapped in panic-catching macros. RAII guards
ensure adapter resources are restored on all exit paths. Per-thread
error storage eliminates cross-thread clobbering. Interior NUL bytes
and empty strings are rejected with diagnostic errors.

### Flash Pipeline Integrity

NRV2B compression includes roundtrip verification (decompress and
compare). Recovery files use atomic writes (temp + rename). Write
retries use 200ms backoff. Option conflicts are detected. Bosch10
checksum correction pointer boundaries are fully validated.

## What We Avoid On Purpose

To reduce the chance of unintended brick behavior:

- No automatic bootloader patching logic is implemented.
- No automatic unlock detection is implemented (unlock state is caller-provided).
- No attempt is made to "guess" ROM-specific patch addresses.

