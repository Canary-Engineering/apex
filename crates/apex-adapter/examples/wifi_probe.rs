use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use tokio::net::TcpStream;

fn usage() -> ! {
    eprintln!(
        "Usage: wifi_probe [adapter_ip]\n\
         \n\
         Defaults:\n\
         - adapter_ip: 192.168.4.1\n\
         \n\
         Example:\n\
         cargo run -p apex-adapter --example wifi_probe -- 192.168.4.1\n\
         \n\
         Env:\n\
         - APEX_WIFI_PROBE_TIMEOUT_MS (default: 500)"
    );
    std::process::exit(2);
}

async fn probe_tcp(ip: IpAddr, port: u16, timeout: Duration) -> bool {
    let addr = SocketAddr::new(ip, port);
    tokio::time::timeout(timeout, TcpStream::connect(addr))
        .await
        .is_ok_and(|r| r.is_ok())
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() > 2 {
        usage();
    }

    let ip: IpAddr = if args.len() == 2 {
        args[1].parse().unwrap_or_else(|_| usage())
    } else {
        IpAddr::V4(Ipv4Addr::new(192, 168, 4, 1))
    };

    let timeout = std::env::var("APEX_WIFI_PROBE_TIMEOUT_MS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .map(Duration::from_millis)
        .unwrap_or(Duration::from_millis(500));

    println!("Probing {ip} (timeout {:?})", timeout);

    // Ports to probe:
    // - 6801: ENET/HSFZ commonly used on BMW tooling
    // - 13400: DoIP (ISO 13400)
    // - 23: telnet (some WiFi OBD adapters expose status/control here)
    // - 35000: common ELM327 WiFi port (some adapters)
    // - 80: generic HTTP
    let ports = [6801u16, 13400, 23, 35000, 80];
    for port in ports {
        let ok = probe_tcp(ip, port, timeout).await;
        println!(
            "tcp/{port:<5} {}",
            if ok { "open" } else { "closed/timeout" }
        );
    }

    println!("\nNext steps:");
    println!(
        "- If tcp/6801 is open: try `cargo run -p apex-adapter --example wifi_read_ecu_id -- {ip}`"
    );
    println!("- If tcp/13400 is open: you likely need a DoIP transport (not implemented in this repo yet).");
    println!("- If only tcp/23 is open: the adapter is likely using a proprietary framing protocol (not implemented in this repo).");
}
