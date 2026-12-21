//! The server over real HTTP, with a made-up Identity Provider that only names its keys.
use ob_infinity::http::{Http, Method, QUICK};
use ob_infinity::records::{Ended, test_race};
use ob_infinity::token::test_issuer::Issuer;
use ob_records::{App, store::Store};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

#[test]
fn games_tell_and_read() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let identity = format!("http://{}", l.local_addr().unwrap());
    let keys = Issuer::new(&identity, 4).keys().to_string();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let _ = c.read(&mut [0; 4096]);
            let _ = write!(c, "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{keys}", keys.len());
        }
    });
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let app = App::new(Store::memory().unwrap(), &format!("{url}/"), &identity);
    app.watch_keys(&identity);
    std::thread::spawn(move || ob_records::serve(app, l, std::future::pending()));

    let http = Http::default();
    let post = |who: &str, aud: &str, body: &str| {
        let t = Issuer::new(&identity, 4).sign(who, aud, ob_infinity::unix_now());
        http.send(
            Method::Post,
            &format!("{url}/v1/events"),
            &[("Authorization", &format!("Bearer {t}"))],
            Some(body.as_bytes()),
            QUICK,
        )
        .unwrap()
    };
    let get = |path: &str| http.send(Method::Get, &format!("{url}{path}"), &[], None, QUICK).unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while post("Ann", &url, "{}").code() == "TOKEN_INVALID" {
        assert!(Instant::now() < end, "the keys");
        std::thread::sleep(Duration::from_millis(50));
    }
    let order = [("Ann", Ended::Finished), ("Bob", Ended::Finished)];
    let batch =
        |who: &str| json!({"version": "0.12.0", "events": [test_race(Some("r7kq-5"), who, &order)]}).to_string();
    assert_eq!(post("Ann", "https://elsewhere.example", &batch("Ann")).status, 401, "a token for another place");
    assert_eq!(
        http.send(Method::Post, &format!("{url}/v1/events"), &[], Some(b"{}"), QUICK).unwrap().code(),
        "TOKEN_REQUIRED"
    );
    for who in ["Ann", "Bob"] {
        let r = post(who, &url, &batch(who));
        assert_eq!((r.status, &r.body["taken"]), (200, &json!(1)), "{:?}", r.body);
    }
    assert_eq!(post("Cid", &url, &batch("Ann")).body["taken"], 0, "somebody else's race");
    let big = json!({"version": "1", "events": vec![Value::Null; 33]}).to_string();
    assert_eq!(post("Ann", &url, &big).status, 413);
    assert_eq!(get("/v1/players/ann").body["online"][0]["wins"], 1);
    assert_eq!(get("/v1/players/Nobody").status, 404);
    assert_eq!(get("/v1/boards/month").body["lines"][0]["name"], "Ann");
    assert_eq!(get("/v1/boards/circuit/4001").body["lines"][0]["value"], 29_000);
    assert_eq!(get("/v1/boards/circuit/4001?by=race&laps=2").body["lines"].as_array().unwrap().len(), 2);
    assert_eq!((get("/v1/boards/tea/1").status, get("/v1/boards/drift/1?by=x").status), (404, 400));
    // One player cannot keep the server busy.
    assert!((0..40).any(|_| post("Ann", &url, "{}").status == 429));
    assert_eq!(post("Bob", &url, "{}").status, 400);
}

#[test]
fn every_request_counts_against_the_address_its_proxy_names() {
    use ob_records::flood::{Flood, Mode};
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let app = App::with_flood(Store::memory().unwrap(), &url, "http://127.0.0.1:9", Flood::new(Mode::Enforce));
    std::thread::spawn(move || ob_records::serve(app, l, std::future::pending()));
    let http = Http::default();
    let get = |from: &str| {
        let h = [("X-Forwarded-For", from)];
        http.send(Method::Get, &format!("{url}/v1/boards/month"), &h, None, QUICK).unwrap()
    };
    // 300 at once, then over the budget: refused (enforce), and only for that address.
    let first_refused = (0..400).position(|_| get("10.0.0.1, 198.51.100.9").status == 429).expect("refused");
    assert!((295..=305).contains(&first_refused), "{first_refused}");
    assert_eq!(get("198.51.100.9").code(), "RATE_LIMITED");
    assert_eq!(get("198.51.100.10").status, 200, "another address is another player");
    assert_eq!(get("10.0.0.1, 198.51.100.10").status, 200, "the proxy's own (last) entry is the one that counts");
}
