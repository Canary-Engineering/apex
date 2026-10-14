//! Dump a BMW transmission controller (EGS / VGS, ZF 8HP/6HP) to a `.bin` over
//! ENET. Read-only — nothing is ever written to the module.
//!
//! Flow: connect ENET → programming session → zero-seed "assume-unlocked"
//! security access (no key sent) → identify the VGS → UDS RequestUpload (0x35) +
//! TransferData (0x36) over the requested address range → write the bytes out.
//!
//! **apex has no EGS memory map yet**, so you must supply the region to read
//! with `--addr` and `--size` (UDS/PFlash address and byte length for your
//! TCU software — from your own RE or a known dump). This mirrors how the engine
//! `dump_ecu` example works, but the engine has a ROM DB and the TCU does not.
//!
//! Requirements: a PC (this is a Rust binary), an **ENET cable** to the car, and
//! a TCU that grants the read. A still-locked module returns a non-zero seed and
//! the dump stops cleanly (apex implements no unlock bypass).
//!
//! Run:
//! ```text
//! cargo run -p apex-tcu --example dump_tcu -- \
//!     <ecu-ip> --addr <hex> --size <hex> [--out <path>] [--port <n>] [--egs-addr <hex>]
//!
//! # e.g. read 512 KB starting at UDS 0x80000000 from the EGS on the ENET gateway:
//! cargo run -p apex-tcu --example dump_tcu -- 192.168.0.10 --addr 80000000 --size 80000
//! ```

use std::net::IpAddr;

use apex_adapter::enet::{EnetAdapter, DEFAULT_TESTER_ADDR, ENET_DEFAULT_PORT};
use apex_tcu::transmission::identify_vgs;
use apex_transport::Transport;
use apex_uds::security_access::SecurityLevel;
use apex_uds::session::DiagnosticSession;
use apex_uds::UdsClient;

struct Args {
    ip: IpAddr,
    addr: u32,
    size: u32,
    out: Option<String>,
    port: u16,
    egs_addr: u8,
    unlock: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut ip = None;
    let mut addr = None;
    let mut size = None;
    let mut out = None;
    let mut port = ENET_DEFAULT_PORT;
    // BMW EGS/transmission commonly answers on logical address 0x18.
    let mut egs_addr = 0x18u8;
    let mut unlock = true;

    let mut it = std::env::args().skip(1);
    let hex = |s: &str| u32::from_str_radix(s.trim_start_matches("0x"), 16);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--addr" => addr = Some(hex(&it.next().ok_or("--addr needs a value")?).map_err(|_| "bad --addr")?),
            "--size" => size = Some(hex(&it.next().ok_or("--size needs a value")?).map_err(|_| "bad --size")?),
            "--out" => out = Some(it.next().ok_or("--out needs a value")?),
            "--port" => port = it.next().ok_or("--port needs a value")?.parse().map_err(|_| "bad --port")?,
            "--egs-addr" => {
                egs_addr = u8::from_str_radix(&it.next().ok_or("--egs-addr needs a value")?, 16)
                    .map_err(|_| "bad --egs-addr")?
            }
            "--no-unlock" => unlock = false,
            other if ip.is_none() && other.parse::<IpAddr>().is_ok() => ip = Some(other.parse().unwrap()),
            other => return Err(format!("unexpected argument '{other}'")),
        }
    }
    Ok(Args {
        ip: ip.ok_or("missing <ecu-ip>")?,
        addr: addr.ok_or("missing --addr")?,
        size: size.ok_or("missing --size")?,
        out,
        port,
        egs_addr,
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
                "usage: dump_tcu <ecu-ip> --addr <hex> --size <hex> \\\n\
                 \t[--out <path>] [--port <n>] [--egs-addr <hex>] [--no-unlock]\n\
                 example: dump_tcu 192.168.0.10 --addr 80000000 --size 80000"
            );
            std::process::exit(2);
        }
    };

    println!(
        "Connecting to {}:{} (tester 0x{DEFAULT_TESTER_ADDR:02X} -> EGS 0x{:02X})...",
        args.ip, args.port, args.egs_addr
    );
    let mut enet = EnetAdapter::new(args.ip)
        .with_port(args.port)
        .with_logical_addrs(DEFAULT_TESTER_ADDR, args.egs_addr);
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
        match uds
            .security_access_assume_unlocked(SecurityLevel::Programming, None)
            .await
        {
            Ok(()) => println!("security access: module open (zero seed), no key sent."),
            Err(e) => {
                eprintln!("security access failed: {e}");
                eprintln!("(the module is locked; apex does not bypass unlocks. Try --no-unlock if your EGS allows reads without it.)");
                std::process::exit(1);
            }
        }
    } else {
        println!("security access: skipped (--no-unlock).");
    }

    // Identify the module (read-only).
    match identify_vgs(&uds).await {
        Ok(info) => println!("VGS/EGS: hw={} sw={}", info.hw_number, info.sw_version),
        Err(e) => eprintln!("(identify failed, continuing with dump: {e})"),
    }

    // Read the requested region via RequestUpload + TransferData.
    println!("Requesting upload of {} bytes at 0x{:08X}...", args.size, args.addr);
    let ecu_max = match uds.request_upload(args.addr, args.size).await {
        Ok(m) => m,
        Err(e) => {
            eprintln!("RequestUpload (0x35) rejected: {e}");
            eprintln!("(the EGS may not permit OBD upload reads — a bench read may be required.)");
            std::process::exit(1);
        }
    };
    let transfer = ecu_max.max(1);
    let total_blocks = (args.size as usize).div_ceil(transfer);
    let mut data = Vec::with_capacity(args.size as usize);
    let mut remaining = args.size as usize;
    for i in 0..total_blocks {
        let block_counter = ((i + 1) % 256) as u8;
        match uds.transfer_data_read(block_counter).await {
            Ok(chunk) => {
                let take = remaining.min(chunk.len());
                data.extend_from_slice(&chunk[..take]);
                remaining = remaining.saturating_sub(take);
            }
            Err(e) => {
                eprintln!("\nTransferData failed at block {}/{}: {e}", i + 1, total_blocks);
                std::process::exit(1);
            }
        }
        if i % 32 == 0 || i + 1 == total_blocks {
            eprint!("\r  reading… {}/{} blocks", i + 1, total_blocks);
        }
    }
    eprintln!();
    let _ = uds.request_transfer_exit().await;

    let out_path = args
        .out
        .unwrap_or_else(|| format!("tcu_{:08X}_{:X}.bin", args.addr, args.size));
    if let Err(e) = std::fs::write(&out_path, &data) {
        eprintln!("failed to write {out_path}: {e}");
        std::process::exit(1);
    }
    println!("\nWrote {} bytes to {out_path}. Nothing was written to the module.", data.len());
}
