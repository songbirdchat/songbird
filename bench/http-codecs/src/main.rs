#![forbid(unsafe_code)]
mod codec;
mod fixtures;
mod replay;

use codec::{Body, Codec};
use criterion::Criterion;
use std::{hint::black_box, time::Duration};

#[cfg(not(test))]
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[cfg(test)]
#[global_allocator]
static COUNTER: songbird_alloc_count::Counting = songbird_alloc_count::Counting;

#[cfg(test)]
fn allocations<T>(f: impl Fn() -> T) -> (u64, u64) {
    use songbird_alloc_count::{count_this_thread, snapshot};
    let (a, b) = snapshot();
    count_this_thread(true);
    for _ in 0..100 {
        black_box(f());
    }
    count_this_thread(false);
    let (x, y) = snapshot();
    assert_eq!((x - a) % 100, 0);
    assert_eq!((y - b) % 100, 0);
    ((x - a) / 100, (y - b) / 100)
}

struct Run {
    criterion: Option<Criterion>,
    http: bool,
    round: usize,
}

impl Run {
    fn case<T: Body>(&mut self, case: &str, path: &'static str, request: &'static str, value: T) {
        let mut order = Codec::ALL;
        order.rotate_left((self.round / 2) % Codec::ALL.len());
        if self.round % 2 == 1 {
            order.reverse();
        }
        for codec in order {
            let bytes = codec.encode(&value);
            assert!(
                codec.decode::<T>(&bytes) == value,
                "{case} {codec:?} mismatch"
            );
            if let Some(c) = &mut self.criterion {
                let prefix = format!("{case}-{codec:?}");
                c.bench_function(&format!("{prefix}-encode"), |b| {
                    b.iter(|| codec.encode(black_box(&value)))
                });
                c.bench_function(&format!("{prefix}-decode"), |b| {
                    b.iter(|| codec.decode::<T>(black_box(&bytes)))
                });
            } else if self.http {
                let (p50, p99) = replay::measure(&value, codec, path, request, &bytes);
                println!(
                    "{},{case},{codec:?},{},{p50},{p99}",
                    self.round,
                    bytes.len()
                );
            } else {
                #[cfg(not(test))]
                println!("{case},{codec:?},{}", bytes.len());
                #[cfg(test)]
                {
                    let (ea, eb) = allocations(|| codec.encode(black_box(&value)));
                    let (da, db) = allocations(|| codec.decode::<T>(black_box(&bytes)));
                    println!("alloc,{case},{codec:?},{},{ea},{eb},{da},{db}", bytes.len());
                }
            }
        }
    }

    fn all(&mut self) {
        use fixtures::*;
        self.case(
            "policy",
            "/v1/account/requests",
            "",
            Policy {
                from: "everyone".into(),
            },
        );
        self.case("keys", "/v1/kt/keys", "", keys());
        self.case("devices4", "/v1/devices", "", devices());
        let label = r#"{"account":"00000000000000000000000000000000","kind":"device_list"}"#;
        self.case("lookup1k", "/v1/kt/lookup", label, lookup(1024));
        self.case("lookup16k", "/v1/kt/lookup", label, lookup(16384));
        self.case("audit64k", "/v1/kt/audit", r#"{"from":1,"to":65}"#, audit());
        self.case("gifs24", "/v1/gifs", "", gifs());
    }
}

fn main() {
    let args = clap::Command::new("songbird-bench-http-codecs")
        .arg(clap::Arg::new("mode").value_parser(["sizes", "micro", "http"]))
        .arg(clap::Arg::new("round").value_parser(clap::value_parser!(usize)))
        .get_matches();
    let mode = args
        .get_one::<String>("mode")
        .map_or("sizes", String::as_str);
    let round = args.get_one::<usize>("round").copied().unwrap_or_default();
    let criterion = (mode == "micro").then(|| {
        Criterion::default()
            .without_plots()
            .with_output_color(false)
            .output_directory(&std::path::PathBuf::from(format!("target/codec-{round}")))
            .sample_size(30)
            .warm_up_time(Duration::from_millis(40))
            .measurement_time(Duration::from_millis(140))
            .nresamples(10000)
    });
    Run {
        criterion,
        http: mode == "http",
        round,
    }
    .all();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_fixtures_round_trip() {
        Run {
            criterion: None,
            http: false,
            round: 0,
        }
        .all();
    }

    #[test]
    fn wire_shapes() {
        let v = fixtures::keys();
        let actual: serde_json::Value = serde_json::from_slice(&Codec::JsonHex.encode(&v)).unwrap();
        assert_eq!(
            actual,
            serde_json::json!({"vrf":hex::encode(&v.vrf),"log":hex::encode(&v.log)})
        );
        assert_eq!(&Codec::MsgArray.encode(&v)[..3], &[0x92, 0xc4, 32]);
        assert_eq!(Codec::MsgMap.encode(&v)[0], 0x82);
        let audit = fixtures::Audit {
            proof: vec![0xab; 1024],
        };
        assert_eq!(Codec::JsonHex.encode(&audit).len(), 2060);
        assert_eq!(Codec::Json64.encode(&audit).len(), 1380);
        assert_eq!(Codec::MsgMap.encode(&audit).len(), 1034);
        assert_eq!(Codec::Protobuf.encode(&audit).len(), 1027);
        assert_eq!(Codec::Postcard.encode(&audit).len(), 1026);
    }
}
