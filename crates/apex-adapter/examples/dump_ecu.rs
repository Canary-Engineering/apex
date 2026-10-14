//! Dump an ECU's flash to a `.bin` file over ENET (read-only).
//!
//! Connects to a BMW ECU over Ethernet (HSFZ), enters a programming session,
//! performs the "assume-unlocked" security-access handshake (sends **no key**),
//! then reads flash via UDS RequestUpload (0x35) + TransferData (0x36) and
//! writes the bytes to a file. **Nothing is ever written to the ECU.**
//!
//! Two scopes:
//!
//! - `--full` (default): the entire flash extent (bootloader + program +
//!   calibration), taken from the static per-ECU memory map. Works even on an
//!   MG1/MD1 ROM that is not in apex's ROM database. This is a forensic /
//!   recovery image — not a tune.
//! - `--cal`: the calibration (tune) area only. For MG1/MD1 this requires the
//!   exact ROM to be present in apex's ROM database (it needs the per-ROM
//!   `cal_start`); an unknown ROM errors clearly.
//!
//! Security access: reading flash normally requires an unlocked ECU. This tool
//! uses the same zero-seed "assume-unlocked" path as the flash pipeline. An
//! already-unlocked ECU (early non-RSA bootloader, FEMTO/bench, or MHD-unlocked)
//! returns a zero seed and the dump proceeds; a locked ECU returns a non-zero
//! seed and the tool stops with a clear message (apex implements no bypasses).
//! Pass `--no-unlock` to skip security access entirely (for ECUs that allow
//! reads without it).
//!
//! Run:
//! ```text
//! cargo run -p apex-adapter --example dump_ecu -- \
//!     <ecu-ip> --family <b58|n54|n55|s55|s58|s63|n13|b48> \
//!     [--full | --cal] [--out <path>] [--port <n>] [--dme-addr <hex>] [--no-unlock]
//!
//! # Full dump of a B58 over the MHD/ENET Wi-Fi gateway:
//! cargo run -p apex-adapter --example dump_ecu -- 192.168.4.1 --family b58 --full
//! ```

use std::net::IpAddr;
use std::sync::atomic::{AtomicU32, Ordering};

use apex_adapter::enet::{EnetAdapter, DEFAULT_TESTER_ADDR, ENET_DEFAULT_PORT};
use apex_backup::{create_backup, create_full_backup};
use apex_common::{EcuId, EngineFamily, Platform, ProgressCallback, ProgressEvent, ProgressPhase};
use apex_transport::Transport;
use apex_uds::security_access::SecurityLevel;
use apex_uds::session::DiagnosticSession;
use apex_uds::UdsClient;

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Full,
    Cal,
}

fn parse_family(s: &str) -> Option<EngineFamily> {
    match s.to_ascii_lowercase().as_str() {
        "b58" => Some(EngineFamily::B58),
        "n54" => Some(EngineFamily::N54),
        "n55" => Some(EngineFamily::N55),
        "s55" => Some(EngineFamily::S55),
        "s58" => Some(EngineFamily::S58),
        "s63" => Some(EngineFamily::S63),
        "n13" => Some(EngineFamily::N13),
        "b48" | "b48gen2" => Some(EngineFamily::B48Gen2),
        _ => None,
    }
}

/// A conservative default platform per family (used only for logging / the
/// EcuId; it does not affect a full-flash dump).
fn default_platform(family: EngineFamily) -> Platform {
    match family {
        EngineFamily::N54 => Platform::ESeries,
        EngineFamily::N55 | EngineFamily::S55 | EngineFamily::N13 => Platform::FSeries,
        EngineFamily::B58 | EngineFamily::S58 | EngineFamily::S63 | EngineFamily::B48Gen2 => {
            Platform::GSeries
        }
    }
}

/// Prints a throttled progress bar to stderr (only when the block index
/// advances by at least 1%).
struct CliProgress {
    last_pct: AtomicU32,
}

impl CliProgress {
    fn new() -> Self {
        Self {
            last_pct: AtomicU32::new(u32::MAX),
        }
    }
}

impl ProgressCallback for CliProgress {
    fn on_progress(&self, event: ProgressEvent) {
        match event.phase {
            ProgressPhase::Reading if event.total_steps > 0 => {
                let pct = event.current_step * 100 / event.total_steps;
                if self.last_pct.swap(pct, Ordering::Relaxed) != pct {
                    eprint!(
                        "\r  reading… {pct:3}%  (block {}/{})",
                        event.current_step, event.total_steps
                    );
                }
            }
            ProgressPhase::Complete => {
                eprintln!("\r  reading… 100%  done.                      ");
            }
            _ => {
                if let Some(msg) = event.message {
                    eprintln!("  {msg}");
                }
            }
        }
    }
}

struct Args {
    ip: IpAddr,
    family: EngineFamily,
    scope: Scope,
    out: Option<String>,
    port: u16,
    dme_addr: u8,
    unlock: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut ip: Option<IpAddr> = None;
    let mut family: Option<EngineFamily> = None;
    let mut scope = Scope::Full;
    let mut out: Option<String> = None;
    let mut port = ENET_DEFAULT_PORT;
    let mut dme_addr = 0x12u8; // BMW DMEs commonly answer on logical address 0x12.
    let mut unlock = true;

    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--full" => scope = Scope::Full,
            "--cal" => scope = Scope::Cal,
            "--no-unlock" => unlock = false,
            "--family" => {
                let v = it.next().ok_or("--family needs a value")?;
                family = Some(parse_family(&v).ok_or(format!("unknown family '{v}'"))?);
            }
            "--out" => out = Some(it.next().ok_or("--out needs a value")?),
            "--port" => {
                let v = it.next().ok_or("--port needs a value")?;
                port = v.parse().map_err(|_| format!("bad port '{v}'"))?;
            }
            "--dme-addr" => {
                let v = it.next().ok_or("--dme-addr needs a value")?;
                dme_addr =
                    u8::from_str_radix(&v, 16).map_err(|_| format!("bad dme-addr '{v}'"))?;
            }
            other if ip.is_none() && other.parse::<IpAddr>().is_ok() => {
                ip = Some(other.parse().unwrap());
            }
            other => return Err(format!("unexpected argument '{other}'")),
        }
    }

    Ok(Args {
        ip: ip.ok_or("missing <ecu-ip>")?,
        family: family.ok_or("missing --family")?,
        scope,
        out,
        port,
        dme_addr,
        unlock,
    })
}

#[tokio::main]
async fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}\n");
            eprintln!(
                "usage: dump_ecu <ecu-ip> --family <b58|n54|n55|s55|s58|s63|n13|b48> \\\n\
                 \t[--full | --cal] [--out <path>] [--port <n>] [--dme-addr <hex>] [--no-unlock]\n\
                 example: dump_ecu 192.168.4.1 --family b58 --full"
            );
            std::process::exit(2);
        }
    };

    let scope_name = match args.scope {
        Scope::Full => "full-flash",
        Scope::Cal => "calibration",
    };
    let ecu_id = EcuId {
        engine_family: args.family,
        platform: default_platform(args.family),
        hw_part_number: String::new(),
        sw_version: String::new(),
        raw_ident: Vec::new(),
    };

    println!(
        "Connecting to {}:{} (tester 0x{DEFAULT_TESTER_ADDR:02X} -> DME 0x{:02X})...",
        args.ip, args.port, args.dme_addr
    );
    let mut enet = EnetAdapter::new(args.ip)
        .with_port(args.port)
        .with_logical_addrs(DEFAULT_TESTER_ADDR, args.dme_addr);

    if let Err(e) = enet.connect().await {
        eprintln!("connect failed: {e}");
        std::process::exit(1);
    }
    println!("connected.");

    let mut uds = UdsClient::new(enet);

    if let Err(e) = uds.enter_session(DiagnosticSession::Programming).await {
        eprintln!("enter programming session failed: {e}");
        std::process::exit(1);
    }
    println!("entered programming session (0x10 0x02).");

    if args.unlock {
        // Supplier level (0x11) is where MG1/MD1 grant access; zero-seed only.
        match uds
            .security_access_assume_unlocked(SecurityLevel::Supplier, Some(&[0xFF, 0xFF, 0xFF, 0xFF]))
            .await
        {
            Ok(()) => println!("security access: ECU open (zero seed), no key sent."),
            Err(e) => {
                eprintln!("security access failed: {e}");
                eprintln!("(run the `probe_mg1_seed` example to inspect lock state, or pass --no-unlock)");
                std::process::exit(1);
            }
        }
    } else {
        println!("security access: skipped (--no-unlock).");
    }

    println!("Dumping {scope_name} region for {}…", args.family);
    let progress = CliProgress::new();
    let result = match args.scope {
        Scope::Full => create_full_backup(&uds, &ecu_id, Some(&progress)).await,
        Scope::Cal => create_backup(&uds, &ecu_id, Some(&progress)).await,
    };

    let backup = match result {
        Ok(b) => b,
        Err(e) => {
            eprintln!("dump failed: {e}");
            std::process::exit(1);
        }
    };

    let out_path = args.out.unwrap_or_else(|| {
        let ts = backup.created_at.format("%Y%m%d-%H%M%S");
        format!("{}_{scope_name}_{ts}.bin", args.family)
    });

    if let Err(e) = std::fs::write(&out_path, &backup.data) {
        eprintln!("failed to write {out_path}: {e}");
        std::process::exit(1);
    }

    println!("\nWrote {} bytes to {out_path}", backup.size);
    println!("  scope    : {scope_name}");
    println!("  crc32    : {:#010X}", backup.checksum);
    println!("\nDone. Nothing was written to the ECU.");
}
