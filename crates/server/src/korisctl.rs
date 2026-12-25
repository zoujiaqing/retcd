//! Diagnostic client. Credentials are read from the environment, never flags.
use base64::{engine::general_purpose::STANDARD, Engine};
use clap::{Parser, Subcommand};
use msgtrans::{RequestOptions, TcpClientConfig, TransportClientBuilder};
use serde_json::{json, Value};
use std::{net::SocketAddr, time::Duration};

#[derive(Parser)]
#[command(
    version,
    about = "Inspect a Koris node over msgtrans. Set KORIS_TOKEN for authenticated requests."
)]
struct Args {
    #[arg(long, default_value = "127.0.0.1:2379")]
    addr: SocketAddr,
    /// Base64 SHA-256 SPKI pin. Required outside loopback.
    #[arg(long)]
    pin: Option<String>,
    #[arg(long, requires = "pin")]
    server_name: Option<String>,
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    Status,
    Members,
    Leases,
    Ttl {
        id: i64,
    },
    Get {
        key: String,
    },
    /// Read KORIS_PASSWORD, print only the resulting token to stdout.
    Login {
        user: String,
    },
}
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let a = Args::parse();
    anyhow::ensure!(
        a.addr.ip().is_loopback() || a.pin.is_some(),
        "remote connections require --pin"
    );
    let mut tcp = TcpClientConfig::new(&a.addr.to_string())?;
    if let Some(pin) = a.pin {
        anyhow::ensure!(STANDARD.decode(&pin)?.len() == 32, "invalid pin");
        tcp = tcp
            .spki_pins([pin])
            .server_name(a.server_name.unwrap_or_else(|| a.addr.ip().to_string()));
    }
    let (op, body) = match a.command {
        Command::Status => ("maintenance.status", json!({})),
        Command::Members => ("cluster.member.list", json!({})),
        Command::Leases => ("lease.leases", json!({})),
        Command::Ttl { id } => ("lease.timetolive", json!({"ID":id.to_string()})),
        Command::Get { key } => ("kv.range", json!({"key":STANDARD.encode(key)})),
        Command::Login { user } => (
            "auth.authenticate",
            json!({"name":user,"password":std::env::var("KORIS_PASSWORD")?}),
        ),
    };
    let mut input = json!({"op":op,"body":body});
    if op != "auth.authenticate" {
        if let Ok(token) = std::env::var("KORIS_TOKEN") {
            input["token"] = json!(token)
        }
    }
    let mut client = TransportClientBuilder::new().protocol(tcp).build().await?;
    tokio::time::timeout(Duration::from_secs(5), client.connect()).await??;
    let reply = client
        .request_with_options(
            serde_json::to_vec(&input)?.into(),
            RequestOptions::default()
                .biz_type(1)
                .timeout(Duration::from_secs(6)),
        )
        .await?;
    let _ = client.disconnect().await;
    let value: Value = serde_json::from_slice(&reply)?;
    if let Some(e) = value.get("error") {
        anyhow::bail!("Koris error {}", e["code"])
    }
    if op == "auth.authenticate" {
        println!(
            "{}",
            value["result"]["token"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("missing token"))?
        )
    } else {
        println!("{}", value["result"])
    }
    Ok(())
}
