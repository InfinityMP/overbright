//! A test client for a verified-play server (#735, scripts/checks/server_image.sh): connects to the address with the
//! certificate fingerprint the server printed, signs in with a key made for that server (kept in KEYDIR) and leaves.
//! Exit 0 and one line "signed in: new player|known player" when it worked; exit 1 and the reason when not.
//!
//!   cargo run -p ob-server --example test_client -- ADDR:PORT FINGERPRINT KEYDIR [NAME]
//!   cargo run -p ob-server --example test_client -- ADDR:PORT FINGERPRINT KEYDIR --refused
//!       connects and submits a run before signing in: the server refuses it and logs the address it sees the client at
//!       (the only place a server logs one); exit 0 and "refused: ..." when it was refused (the check reads the log)
use ob_net::player_key::KeyStore;
use ob_net::verified::connect;
use std::time::Duration;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() < 3 {
        eprintln!("usage: test_client ADDR:PORT FINGERPRINT KEYDIR [NAME]");
        std::process::exit(2);
    }
    let addr = a[0].parse().unwrap_or_else(|e| fail(&format!("address {:?}: {e}", a[0])));
    let hex: String = a[1].chars().filter(|c| *c != '-').collect();
    let bytes: Vec<u8> = (0..hex.len() / 2).filter_map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()).collect();
    let pin: [u8; ob_net::FINGERPRINT_LEN] = bytes.try_into().unwrap_or_else(|_| fail("the fingerprint is not hex of the right length"));
    let refused_probe = a.get(3).is_some_and(|x| x == "--refused");
    let name = a.get(3).map(String::as_str).filter(|n| *n != "--refused").unwrap_or("Test client");
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    if refused_probe {
        let r = rt.block_on(async {
            let mut c = connect(addr, Some(pin), None, Duration::from_secs(10)).await.map_err(|e| format!("connect: {e}"))?;
            let key = KeyStore::new(&a[2]).key_for(&c.server_cert_hash()).map_err(|e| format!("key: {e}"))?;
            let r = c.submit_run(&key, b"OBSIM 1 schema=ob.run/1.2\nEND\n").await;
            c.close().await;
            Ok::<String, String>(format!("{r:?}"))
        });
        match r {
            Ok(r) if r.contains("Err") => println!("refused: {r}"),
            Ok(r) => fail(&format!("the server did not refuse a run before sign-in: {r}")),
            Err(e) => fail(&e),
        }
        return;
    }
    let new = rt.block_on(async {
        let mut c = connect(addr, Some(pin), None, Duration::from_secs(10)).await.map_err(|e| format!("connect: {e:?}"))?;
        let key = KeyStore::new(&a[2]).key_for(&c.server_cert_hash()).map_err(|e| format!("key: {e}"))?;
        let new = c.sign_in(&key, name).await.map_err(|e| format!("sign in: {e:?}"))?;
        c.close().await;
        Ok::<bool, String>(new)
    });
    match new {
        Ok(new) => println!("signed in: {}", if new { "new player" } else { "known player" }),
        Err(e) => fail(&e),
    }
}

fn fail(why: &str) -> ! {
    eprintln!("test_client: {why}");
    std::process::exit(1)
}
