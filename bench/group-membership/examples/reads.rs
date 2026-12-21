//! Private LAN, ephemeral TLS server for the anonymous log cost study.
//! Only aggregate TLS record counts in bytes are recorded, never addresses or headers.
use rustls::{ServerConfig, ServerConnection, StreamOwned, pki_types::PrivatePkcs8KeyDer};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{SocketAddrV4, TcpListener, TcpStream},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

struct Wire {
    tcp: TcpStream,
    up: usize,
    down: usize,
}
impl Read for Wire {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.tcp.read(buf)?;
        self.up += n;
        Ok(n)
    }
}
impl Write for Wire {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.tcp.write(buf)?;
        self.down += n;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}
type Count = (usize, usize, usize, usize);
fn serve(tcp: TcpStream, cfg: Arc<ServerConfig>, tx: mpsc::Sender<Count>) -> io::Result<()> {
    tcp.set_nonblocking(false)?;
    tcp.set_read_timeout(Some(Duration::from_secs(10)))?;
    tcp.set_write_timeout(Some(Duration::from_secs(10)))?;
    tcp.set_nodelay(true)?;
    let conn = ServerConnection::new(cfg).map_err(io::Error::other)?;
    let mut stream = BufReader::new(StreamOwned::new(
        conn,
        Wire {
            tcp,
            up: 0,
            down: 0,
        },
    ));
    let mut binding = None;
    for _ in 0..28 {
        let mut reader = stream.by_ref().take(8192);
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let Some((method, path)) = line
            .trim_end()
            .strip_suffix(" HTTP/1.1")
            .and_then(|l| l.split_once(" /bench/"))
        else {
            break;
        };
        let Ok(phase @ 1..=14) = path.parse::<usize>() else {
            break;
        };
        let put = matches!(phase, 1 | 14);
        if method != if put { "PUT" } else { "GET" } {
            break;
        }
        let mut scope = None;
        let mut len = 0;
        loop {
            line.clear();
            reader.read_line(&mut line)?;
            if line == "\r\n" {
                break;
            }
            let Some((k, v)) = line.trim_end().split_once(':') else {
                return Ok(());
            };
            match k.to_ascii_lowercase().as_str() {
                "unidentified-access-key" if scope.is_none() && v.trim().len() == 32 => {
                    scope = Some(v.trim().to_owned())
                }
                "content-length" => len = v.trim().parse::<usize>().unwrap_or(usize::MAX),
                "host" => (),
                _ => return Ok(()),
            }
        }
        let Some(scope) = scope else { break };
        let first = binding.is_none();
        let key = (phase, scope);
        if binding.get_or_insert_with(|| key.clone()) != &key || len != if put { 1024 } else { 0 } {
            break;
        }
        stream.read_exact(&mut [0; 1024][..len])?;
        let tls = stream.get_mut();
        let n = if put { 2 } else { 1024 };
        let mut reply = format!("HTTP/1.1 200 OK\r\nContent-Length: {n}\r\n\r\n").into_bytes();
        reply.resize(reply.len() + n, 0);
        tls.write_all(&reply)?;
        tls.flush()?;
        let wire = &mut tls.sock;
        if tx
            .send((phase, usize::from(first), wire.up, wire.down))
            .is_err()
        {
            break;
        }
        wire.up = 0;
        wire.down = 0;
    }
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Ignore argv[0]. Parse only a private IPv4 address and an unprivileged port.
    let arg = std::env::args_os().nth(1); // nosemgrep: rust.lang.security.args-os.args-os
    let addr: SocketAddrV4 = arg
        .and_then(|v| v.into_string().ok())
        .ok_or("supply private IP:port")?
        .parse()?;
    if !addr.ip().is_private() || addr.port() < 1024 {
        return Err("supply a private IPv4 address and port >= 1024".into());
    }
    let listener = TcpListener::bind(addr)?;
    listener.set_nonblocking(true)?;
    let id = rcgen::generate_simple_self_signed(vec![addr.ip().to_string()])?;
    let mut cfg = ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])?
    .with_no_client_auth()
    .with_single_cert(
        vec![id.cert.der().clone()],
        PrivatePkcs8KeyDer::from(id.signing_key.serialize_der()).into(),
    )?;
    cfg.send_tls13_tickets = 0;
    let cfg = Arc::new(cfg);
    fs::write("target/reads.der", id.cert.der())?;
    let (tx, rx) = mpsc::channel();
    let start = Instant::now();
    let mut counts = [[0usize; 4]; 16];
    let mut total = 0;
    let mut connections = 0;
    println!("Waiting for meter");
    while start.elapsed() < Duration::from_secs(240) && total < 392 {
        if let Ok((tcp, _)) = listener.accept() {
            if connections >= 420 {
                return Err("connection limit".into());
            }
            connections += 1;
            let (cfg, tx) = (cfg.clone(), tx.clone());
            thread::spawn(move || {
                let _ = serve(tcp, cfg, tx);
            });
        }
        while let Ok((p, first, up, down)) = rx.try_recv() {
            counts[p][0] += 1;
            counts[p][1] += first;
            counts[p][2] += up;
            counts[p][3] += down;
            total += 1;
            if counts[p][0] == 28 {
                println!("phase {p} complete")
            }
        }
        thread::sleep(Duration::from_millis(1));
    }
    let mut out = "phase,requests,handshakes,tls_up,tls_down\n".to_owned();
    for (p, [n, h, u, d]) in counts.into_iter().enumerate() {
        out.push_str(&format!("{p},{n},{h},{u},{d}\n"));
    }
    fs::write("target/reads-server.csv", out)?;
    if total != 392 {
        return Err("incomplete run".into());
    }
    Ok(())
}
