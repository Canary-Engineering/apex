use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn usage() -> ! {
    eprintln!(
        "Usage: mhd_wifi_probe [adapter_ip]\n\
         \n\
         Defaults:\n\
         - adapter_ip: 192.168.4.1\n\
         \n\
         Example:\n\
         cargo run -p apex-adapter --example mhd_wifi_probe -- 192.168.4.1\n\
         \n\
         Env:\n\
         - APEX_MHD_WIFI_PROBE_TIMEOUT_MS (default: 500)"
    );
    std::process::exit(2);
}

async fn probe_tcp(ip: IpAddr, port: u16, timeout: Duration) -> bool {
    let addr = SocketAddr::new(ip, port);
    tokio::time::timeout(timeout, TcpStream::connect(addr))
        .await
        .is_ok_and(|r| r.is_ok())
}

async fn try_http_v(ip: IpAddr, timeout: Duration) -> Option<String> {
    let addr = SocketAddr::new(ip, 5377);
    let mut stream = tokio::time::timeout(timeout, TcpStream::connect(addr))
        .await
        .ok()?
        .ok()?;

    // Common MHD adapter endpoints observed in the wild:
    // - /v   (version)
    // - /ota (firmware update)
    let req = format!(
        "GET /v HTTP/1.0\r\nHost: {ip}\r\nConnection: close\r\n\r\n"
    );
    tokio::time::timeout(timeout, stream.write_all(req.as_bytes()))
        .await
        .ok()?
        .ok()?;

    let mut buf = vec![0u8; 4096];
    let n = tokio::time::timeout(timeout, stream.read(&mut buf))
        .await
        .ok()?
        .ok()?;
    if n == 0 {
        return None;
    }

    let text = String::from_utf8_lossy(&buf[..n]).to_string();
    Some(text)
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

    let timeout = std::env::var("APEX_MHD_WIFI_PROBE_TIMEOUT_MS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .map(Duration::from_millis)
        .unwrap_or(Duration::from_millis(500));

    println!("Probing {ip} (timeout {:?})", timeout);

    // Ports to probe:
    // - 6801: ENET/HSFZ commonly used on BMW tooling
    // - 13400: DoIP (ISO 13400)
    // - 23: commonly reported for some WiFi OBD adapters (incl. MHD Universal)
    // - 5377: MHD adapter HTTP endpoints (/v, /ota)
    // - 35000: common ELM327 WiFi port (not expected for MHD, but quick to check)
    // - 80: generic HTTP
    let ports = [6801u16, 13400, 23, 5377, 35000, 80];
    for port in ports {
        let ok = probe_tcp(ip, port, timeout).await;
        println!(
            "tcp/{port:<5} {}",
            if ok { "open" } else { "closed/timeout" }
        );
    }

    if probe_tcp(ip, 5377, timeout).await {
        match try_http_v(ip, timeout).await {
            Some(resp) => {
                // Print just a small prefix; this endpoint often returns HTML.
                let prefix: String = resp.chars().take(240).collect();
                println!("\nhttp://{ip}:5377/v responded (prefix):\n{prefix}");
            }
            None => {
                println!("\nhttp://{ip}:5377/v did not return any data");
            }
        }
    }

    println!("\nNext steps:");
    println!("- If tcp/6801 is open: try `cargo run -p apex-adapter --example enet_scan -- {ip} 6801 0xF4`");
    println!("- If tcp/13400 is open: you likely need a DoIP transport (not implemented in this repo yet).");
    println!("- If only tcp/23 is open: the adapter is likely using a proprietary framing protocol (not implemented in this repo).");
}
