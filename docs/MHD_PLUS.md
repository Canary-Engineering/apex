# MHD+ Features: Map Switching, Cluster Gauge & Live Adjustments

How MHD+ implements its live features, from firmware RE, and how that maps to
apex. Detailed RE process notes (artifacts, REA sessions) live in the RE
workspace at `dev/MHD/MHD_PLUS_MAPSWITCH_GAUGE.md`; this is the distilled
reference for the apex codebase.

Evidence: stock vs. `*_MapSwitchBase.bin` DME dumps, XDF (`00003076501103.xdf`,
B58 Gen1 MG1CS003), XDF bin-compares, and the N55 MEVD17.2 A2L
`DME861_R1C9J8B3B` (measurement list + UserChannels).

---

## 1. The MHD+ calibration extension region

Stock ROMs leave a block of calibration space filled with `0xC3`. MHD+ claims it
for all its custom features. The per-ROM `MapSwitchBase` template seeds this
region; per-feature patches then flip enable bytes and write tables.

- **B58 Gen1 (MG1CS003):** control block `0x7104CE..0x71065D`, data region
  `0x710000..0x719FFF` (~40 KB). (apex: `apex-flash/src/mapswitch_base.rs`.)
- Region address is **ROM-specific** (MEVD17.2 and later MG1 use `0x7E85xx` /
  `0x1DFxxx`), hence per-ROM templates `{ROMID}_MapSwitchBase.bin`.
- Stock fill shows in compares as enable bytes = `195` (`0xC3`) → `0` after
  MapSwitchBase; 16-bit tables = `50115` (`0xC3C3`).

### 1a. MHD `*_mapswitch.bin` / `MapSwitchBase.bin` and the DST CRC

On a real 440i MHD backup (ROM `00003076501D02`) the `_mapswitch.bin` is the
stock image with only `0x710000..0x719FFF` changed; the MapSwitchBase
templates in `BMW-XDFs/B58gen1` behave the same. Neither updates the DST
block's SGBM CRC-32 (see `BOSCH_CHECKSUMS.md`), so the CRC must be recomputed
before flashing; `flash_ecu` does this for MG1CS003 (MPC5777M).

## 2. Map switching (static side — known)

- **4 map slots**: Map 1 (base) + Maps 2/3/4. Every switchable parameter has
  per-slot table copies (XDF `… (Map 2/3/4)`).
- Control bytes (B58 Gen1, each stock `0xC3`):

  | Table | Addr |
  |-------|------|
  | Enable Map Switch | `0x7104CE` |
  | Active Map Slots | `0x7104CF` |
  | Inhibit Mapswitch Controls | `0x7104D5` |
  | Inhibit Steering Wheel Cruise Controls | `0x7104D0` |
  | Inhibit BC Button Controls | `0x7104D1` |
  | Enable Mapswitch for Perf. Gauge Tables | `0x71065D` |
  | Codeword for MHD+ Errors (Inhibit Limp) | `0x7105F4` (4 B, bit flags `Inhibit Limp - MHDxxx`) |

- No new hardware input: the `Inhibit … Controls` bytes repurpose the existing
  steering-wheel cruise stalk and BC button to select/cycle map slots.
- apex models the permission side in `apex-flash/src/options.rs`; the toggle
  patching (fixed addresses ≥ `0x710000`) in `apex-flash/src/patch.rs`.

## 3. Cluster gauges (two distinct mechanisms)

### 3a. Sport power-torque gauge (static re-scale)
BMW's Sport/Efficient-Dynamics gauge needle is positioned by the DME map
`KF_EDA_ANZ_SPORT_MDK_IST` (XDF "Performance gauge scaling"): 6×6, axes = actual
torque (Nm) × RPM, output Nm, stock table `0x68A554` (B58 Gen1). A tune makes
more torque than stock → the stock map pegs the gauge, so MHD+ **re-scales** it
(with per-map variants) and `Enable Mapswitch for Perf. Gauge Tables` switches
the scaling per active slot.

### 3b. Tachometer as map indicator (live RAM override)
Switching a map jerks the **RPM needle** to a map-coded value (≈2000/3000/4000 =
map 2/3/4), then restores true RPM. This is **not** a cal table — it is a live
write to the DME's displayed-RPM variable that the KOMBI reads, strobed via
`Status_tgl_kombi_update_disp`. See the candidate table below.

## 4. Why it stays driveable
`Codeword for MHD+ Errors (Inhibit Limp)` (`0x7105F4`, stock `0xC3C3C3C3`,
`0x00000000` after MapSwitchBase) suppresses limp mode for MHD+-origin faults.
Each `Inhibit Limp - MHDxxx` XDF flag is one bit of this word.

## 5. Live-adjustment RAM candidates (bench-unconfirmed)

The **live** side — current active slot, button events, needle/flap writes — is
DME RAM, not calibration. apex holds these as `0xFFFFFFFF` placeholders in
`apex-uds/src/memory.rs`, guarded by `is_placeholder_address`. Below are starting
points from the N55 MEVD17.2 A2L (`DME861_R1C9J8B3B`). **All are candidates for
that ROM's RAM space only; MG1/B58 differs. Confirm by live 0x23/0x3D capture
before wiring any into code.**

| apex placeholder | Candidate (A2L) | Addr | Size | Confidence |
|------------------|-----------------|------|------|------------|
| `RAM_TACH_OVERRIDE` | `Status_pia_anzeige_rpm_vs` | `0x50802D54` | 2 B | strong — displayed-RPM the KOMBI reads; corroborated by CAN `Com_*_DispRpmEng*` |
| `RAM_EXHAUST_FLAP_MODE` | `AKR_stSollPosExtEgFlap` (also `PFltDes_flgEgFlapOpen` `0x400030FF`) | `0x4002518C` | — | medium — exhaust-flap setpoint position |
| `RAM_ACTIVE_MAP_SLOT` | — | — | 1 B | none — MHD+ custom state, absent from factory A2L; capture only |
| `RAM_ETHANOL_CONTENT` | — | — | — | none — read from aftermarket flex sensor over CAN, not a native ROM var |
| `RAM_CEL_CONTROL` | — | — | — | none — likely IOControl (0x2F) or custom code, not a direct RAM write |

Cluster display push path (shared by 3b): `Status_tgl_kombi_disp` `0x50802C23`,
`Status_tgl_kombi_avai_disp` `0x5080B276`, `…_pos_disp` `0x5080B277`,
`…_update_disp` `0x5080B278`.

## 6. apex coverage summary

| Piece | apex | Status |
|-------|------|--------|
| Extension-region overlay / MapSwitchBase | `mapswitch_base.rs` | Done |
| Fixed-address toggle patching | `patch.rs` | Done |
| Control-permission model | `options.rs` | Done |
| Per-ROM MapSwitchBase templates | runtime file | External data |
| Sport-gauge re-scale (cal tables) | tune-format | Done (data) |
| Live RAM: slot / tach / flap / ethanol / CEL | `memory.rs` placeholders | **Open — bench RE (§5)** |
