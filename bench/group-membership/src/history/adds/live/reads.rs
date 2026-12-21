//! Synthetic transport only. Each log has its own scope and its own connection.
use super::*;
use songbird_session::{Http, MeterRequest};
use std::{
    fs,
    net::SocketAddrV4,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::time::{Instant as Clock, sleep_until};

fn now() -> Trial<u128> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())
}

pub(super) fn run(addr: SocketAddrV4, peer: Vec<u8>) -> Trial<()> {
    let tls = ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])?
    .with_root_certificates(roots(peer)?)
    .with_no_client_auth();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let dir = crate::meter_dir()?;
            let http = Http::new(tokio::runtime::Handle::current(), Arc::new(tls), None);
            let mut csv =
                String::from("phase,workload,start_ms,end_ms,requests,median_us,max_us\n");
            let workloads = [
                "idle", "put", "one", "four", "five", "sixteen", "resume", "grouped",
            ];
            for (i, &name) in workloads.iter().chain(workloads.iter().rev()).enumerate() {
                http.end_burst();
                fs::write(
                    dir.join("live-status"),
                    format!("Wi-Fi · {} of 16 · {name}", i + 1),
                )?;
                let start = now()?;
                let clock = Clock::now();
                let mut times = Vec::new();
                if name != "idle" {
                    for j in 0..28 {
                        sleep_until(clock + Duration::from_millis(j * 250)).await;
                        if name == "resume" && j % 4 == 0 {
                            http.end_burst();
                        }
                        let scope = match name {
                            "four" | "resume" => j % 4,
                            "five" => j % 5,
                            "sixteen" => j % 16,
                            "grouped" => {
                                if j < 24 {
                                    j / 2
                                } else {
                                    j - 12
                                }
                            }
                            _ => 0,
                        };
                        let put = name == "put";
                        let req = MeterRequest::new(
                            if put { "PUT" } else { "GET" },
                            format!("https://{addr}/bench/{i:02}"),
                        )
                        .header("unidentified-access-key", format!("{scope:032x}"))
                        .burst();
                        let req = if put { req.body(vec![0; 1024]) } else { req };
                        let begin = Clock::now();
                        let response = http.send(req, Duration::from_secs(8)).await?;
                        times.push(begin.elapsed().as_micros());
                        check(
                            response.status == 200
                                && response.body.len() == if put { 2 } else { 1024 },
                        )?;
                    }
                }
                sleep_until(clock + Duration::from_secs(7)).await;
                let end = now()?;
                times.sort_unstable();
                let median = if times.is_empty() {
                    0
                } else {
                    (times[13] + times[14]) / 2
                };
                csv.push_str(&format!(
                    "{i},{name},{start},{end},{},{median},{}\n",
                    times.len(),
                    times.last().copied().unwrap_or_default()
                ));
                fs::write(dir.join("reads.csv"), &csv)?;
            }
            http.end_burst();
            Ok(())
        })
}
