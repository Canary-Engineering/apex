//! Read-only MG1/MD1 security-access seed probe over ENET.
//!
//! Connects to a BMW ECU over Ethernet (HSFZ), enters a programming session,
//! and sends a single SecurityAccess `RequestSeed` (0x27 0x11, supplier level)
//! with the tester-id payload `FF FF FF FF`. It then prints the seed the ECU
//! returns and classifies the lock state.
//!
//! **This probe never sends a key and never writes to the ECU.** It is purely
//! diagnostic: it tells you whether apex's "already-unlocked" flash path will
//! work on your specific ECU *before* you attempt a real flash.
//!
//! - **All-zero seed**  → ECU is already unlocked (early non-RSA bootloader,
//!   FEMTO/bench, or MHD-unlocked). The apex flash path will proceed with no
//!   key.
//! - **Non-zero seed**  → ECU is locked. apex will refuse to flash it (it does
//!   not implement unlock bypasses); unlock it externally first.
//!
//! Run:
//! ```text
//! cargo run -p apex-adapter --example probe_mg1_seed -- <ecu-ip> [port] [dme-addr-hex]
//! # e.g. a DME typically answers on logical address 0x12:
//! cargo run -p apex-adapter --example probe_mg1_seed -- 192.168.0.10 6801 12
//! ```
//! For the MHD/ENET Wi-Fi gateway the IP is often `192.168.4.1` (port 6801).

use std::net::IpAddr;

use apex_adapter::enet::{EnetAdapter, DEFAULT_TESTER_ADDR, ENET_DEFAULT_PORT};
use apex_transport::Transport;
use apex_uds::security_access::SecurityLevel;
use apex_uds::session::DiagnosticSession;
use apex_uds::UdsClient;

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let ip: IpAddr = match args.next().and_then(|s| s.parse().ok()) {
        Some(ip) => ip,
        None => {
            eprintln!(
                "usage: probe_mg1_seed <ecu-ip> [port] [dme-addr-hex]\n\
                 example: probe_mg1_seed 192.168.0.10 6801 12"
            );
            std::process::exit(2);
        }
    };
    let port: u16 = args
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(ENET_DEFAULT_PORT);
    // BMW DMEs commonly answer on logical address 0x12; default to it here.
    let dme_addr: u8 = args
        .next()
        .and_then(|s| u8::from_str_radix(&s, 16).ok())
        .unwrap_or(0x12);

    println!("Connecting to {ip}:{port} (tester 0x{DEFAULT_TESTER_ADDR:02X} -> DME 0x{dme_addr:02X})...");

    let mut enet = EnetAdapter::new(ip)
        .with_port(port)
        .with_logical_addrs(DEFAULT_TESTER_ADDR, dme_addr);

    if let Err(e) = enet.connect().await {
        eprintln!("connect failed: {e}");
        std::process::exit(1);
    }
    println!("connected.");

    let mut uds = UdsClient::new(enet);

    // Programming session is where MG1 supplier-level 0x27 is normally granted.
    // This is not a write; the ECU returns to normal operation on session
    // timeout once we disconnect.
    if let Err(e) = uds.enter_session(DiagnosticSession::Programming).await {
        eprintln!("enter programming session failed: {e}");
        eprintln!("(the ECU may require a different session or target address)");
        std::process::exit(1);
    }
    println!("entered programming session (0x10 0x02).");

    // Supplier-level RequestSeed with tester id FF FF FF FF. Read-only.
    match uds
        .request_security_seed(SecurityLevel::Supplier, Some(&[0xFF, 0xFF, 0xFF, 0xFF]))
        .await
    {
        Ok(seed) => {
            let hex: String = seed.iter().map(|b| format!("{b:02X}")).collect();
            println!("\nRequestSeed (0x27 0x11) response:");
            println!("  seed = [{hex}]  ({} bytes)", seed.len());
            if seed.is_empty() || seed.iter().all(|&b| b == 0) {
                println!(
                    "  => ZERO seed: ECU is ALREADY UNLOCKED. apex's no-key flash \
                     path will work on this ECU."
                );
            } else {
                println!(
                    "  => NON-ZERO seed: ECU is LOCKED. apex will not flash it \
                     without an external unlock (it does not implement bypasses)."
                );
            }
        }
        Err(e) => {
            eprintln!("\nRequestSeed failed: {e}");
            eprintln!(
                "If the ECU rejected the sub-function, it may use a different \
                 security level or need a different session/target address."
            );
            std::process::exit(1);
        }
    }

    println!("\nDone. No key was sent and nothing was written.");
}
