# Codebase Index and Readiness Snapshot

Last updated: 2026-02-24

This document captures a practical index of the current `apex` workspace and a direct answer to:

- "Is the project ready if we have the seed/key algorithm?"

## Repository Snapshot

- Workspace files tracked by `rg --files`: `124`
- Crates: `12`
- Discovered tests (`cargo test --workspace -- --list`): `569`
- Current branch: `main`

## Crate Inventory

| Crate | Rust/TOML Files | Approx LOC |
|---|---:|---:|
| `apex-adapter` | 15 | 2,530 |
| `apex-backup` | 3 | 424 |
| `apex-common` | 18 | 6,494 |
| `apex-compress` | 3 | 669 |
| `apex-ffi` | 3 | 3,188 |
| `apex-flash` | 17 | 8,414 |
| `apex-metrics` | 10 | 2,087 |
| `apex-test-utils` | 2 | 522 |
| `apex-transport` | 3 | 656 |
| `apex-tune-format` | 2 | 1,156 |
| `apex-uds` | 15 | 3,664 |
| `apex-xdf` | 4 | 607 |

## Readiness Answer

Short answer: **No. Having a seed/key algorithm alone is not enough for production readiness.**

### Why

1. The project is still explicitly marked untested on real vehicles/ECUs (`README.md`).
2. The flash pipeline currently performs programming-level security access (`0x27 0x01/0x02`) in `apex-flash`.
3. For several ECU families, programming-level derivation paths are still documented as hypotheses/placeholders and hardware-unverified in `apex-uds`.
4. On modern ECUs, seed/key (UDS layer) is only one security layer; boot/security-signature enforcement is separate.
5. Remaining work includes hardware validation, KWP2000 client implementation for legacy paths, and unresolved live-adjust RAM address work.

## Practical Conclusion

Even with a correct seed/key implementation, the project should still be treated as:

- strong protocol/tooling foundation,
- not yet fully validated for real-vehicle production use,
- requiring staged HIL and on-vehicle validation before claiming end-to-end readiness.
