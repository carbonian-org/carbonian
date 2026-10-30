//! The differential test: `tests/gen_vectors.py` feeds about 22,000 inputs (canned packets,
//! every truncation, mutations, random bytes) to `netwatchlib.py`, the Python daemon's code,
//! and this checks that every parser here gives the same answer. Skipped, with a note,
//! when python3 or the Python sources are not there (a build outside the repository).

use std::fmt::Write as _;
use std::process::Command;

use crate::json::{self, Json};
use crate::{conf, monitor, parse, procfs};

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex from the generator"))
        .collect()
}

fn hello(h: Option<parse::Hello>) -> Json {
    h.map_or(Json::Null, |h| {
        let mut o = Json::obj();
        o.set("sni", h.sni).set("alpn", h.alpn).set("ech", h.ech);
        o
    })
}

fn rust_answer(kind: &str, input: &Json) -> Json {
    let text = || input.as_str().expect("a string input");
    let bytes = || hex(text());
    match kind {
        "packet" => parse::parse_packet(&bytes()).map_or(Json::Null, |p| {
            let mut o = Json::obj();
            o.set("ver", u32::from(p.ver))
                .set("proto", p.proto)
                .set("src", p.src)
                .set("dst", p.dst)
                .set("sport", p.sport)
                .set("dport", p.dport)
                .set("flags", u32::from(p.flags))
                .set(
                    "payload",
                    p.payload.iter().fold(String::new(), |mut s, b| {
                        let _ = write!(s, "{b:02x}");
                        s
                    }),
                )
                .set(
                    "icmp",
                    p.icmp.map(|(a, b)| vec![u32::from(a), u32::from(b)]),
                );
            o
        }),
        "dns" => parse::parse_dns(&bytes()).map_or(Json::Null, |d| {
            let questions: Vec<Json> = d
                .questions
                .into_iter()
                .map(|(n, t)| Json::Arr(vec![n.into(), t.into()]))
                .collect();
            let answers: Vec<Json> = d
                .answers
                .into_iter()
                .map(|a| {
                    let mut o = Json::obj();
                    o.set("name", a.name)
                        .set("type", a.rtype)
                        .set("ttl", a.ttl)
                        .set("data", a.data)
                        .set("hints", a.hints);
                    o
                })
                .collect();
            let mut o = Json::obj();
            o.set("id", d.id)
                .set("qr", d.qr)
                .set("rcode", d.rcode)
                .set("questions", Json::Arr(questions))
                .set("answers", Json::Arr(answers));
            o
        }),
        "tls" => hello(parse::parse_client_hello(&bytes(), true)),
        "tlsbare" => hello(parse::parse_client_hello(&bytes(), false)),
        "quic" => hello(parse::parse_quic_initial(&bytes())),
        "http" => parse::parse_http_request(&bytes()).map_or(Json::Null, |h| {
            let mut o = Json::obj();
            o.set("method", h.method)
                .set("target", h.target)
                .set("host", h.host)
                .set("url", h.url);
            o
        }),
        "scope" => monitor::scope_of(text()).into(),
        "redact" => {
            let Json::Arr(a) = input else {
                panic!("redact takes a list")
            };
            let args: Vec<String> = a
                .iter()
                .map(|x| x.as_str().expect("strings").to_string())
                .collect();
            procfs::redact_cmd(&args).into()
        }
        "duration" => conf::parse_duration(text()).into(),
        "conf" => {
            let c = conf::from_text(text());
            let mut o = Json::obj();
            o.set("interfaces", c.interfaces)
                .set("loopback", c.loopback)
                .set("log_dir", c.log_dir)
                .set("keep", c.keep);
            o
        }
        other => panic!("unknown vector kind {other}"),
    }
}

/// Equal, with an integer and a float of the same value taken as equal (Python's 2592000 is
/// this side's 2592000.0) and object keys compared in order.
fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Int(x), Json::Float(y)) | (Json::Float(y), Json::Int(x)) => {
            (*x as f64 - y).abs() < 1e-9
        }
        (Json::Float(x), Json::Float(y)) => (x - y).abs() < 1e-9,
        (Json::Arr(x), Json::Arr(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q))
        }
        (Json::Obj(x), Json::Obj(y)) => {
            x.len() == y.len()
                && x.iter()
                    .zip(y)
                    .all(|((k1, v1), (k2, v2))| k1 == k2 && same(v1, v2))
        }
        _ => a == b,
    }
}

#[test]
fn vectors_match_python() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let script = format!("{dir}/tests/gen_vectors.py");
    let run = Command::new("python3").arg("-I").arg(&script).output();
    let Ok(out) = run else {
        eprintln!("skipped: python3 is not available");
        return;
    };
    assert!(
        out.status.success(),
        "gen_vectors.py failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).expect("UTF-8 from the generator");
    let (mut total, mut bad) = (0usize, Vec::new());
    for line in text.lines() {
        let v = json::parse(line).expect("a JSON line from the generator");
        let kind = v
            .get("kind")
            .and_then(Json::as_str)
            .expect("kind")
            .to_string();
        let input = v.get("in").expect("in");
        let want = v.get("out").expect("out");
        let got = rust_answer(&kind, input);
        total += 1;
        if !same(&got, want) {
            bad.push(format!(
                "{kind} {}\n  python: {}\n  rust:   {}",
                input.dump(),
                want.dump(),
                got.dump()
            ));
        }
    }
    assert!(total > 20_000, "only {total} vectors");
    assert!(
        bad.is_empty(),
        "{} of {total} differ; first ones:\n{}",
        bad.len(),
        bad[..bad.len().min(8)].join("\n")
    );
    eprintln!("{total} vectors, all the same as netwatchlib.py");
}
