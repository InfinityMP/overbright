//! The client against the services' own programs, run locally (docs/developing/infinity.md, "Tests"). Ignored otherwise:
//! it makes up two gamertags, so never point it at the live services (it refuses an address that is not local).
use ob_infinity::beholder::Hosted;
use ob_infinity::http::{Http, Method, is_local};
use ob_infinity::records::{Ended, Lap, Own, Race, Source, What};
use ob_infinity::service::{Config, Playing, Service, Status};
use ob_infinity::token::server_of;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const CODE: &str = "R7KQ-2XMB-T4A";
const WAIT: Duration = Duration::from_secs(5);

fn until(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(40);
    while !f() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn local(var: &str) -> String {
    let v = std::env::var(var).unwrap_or_else(|_| panic!("{var} is not set"));
    assert!(is_local(&v), "{var} must be a local address");
    v
}

#[test]
#[ignore = "needs OB_LIVE_IDENTITY, OB_LIVE_BEHOLDER and OB_LIVE_RECORDS: the services' programs, run locally"]
fn the_services_themselves() {
    let (identity, beholder, records) =
        (local("OB_LIVE_IDENTITY"), local("OB_LIVE_BEHOLDER"), local("OB_LIVE_RECORDS"));
    let http = Http::default();
    let post = |path: &str, auth: Option<&str>, body: Value| {
        let headers: Vec<(&str, &str)> = auth.iter().map(|a| ("Authorization", *a)).collect();
        let r = http.send(
            Method::Post,
            &format!("{identity}/identity/v1{path}"),
            &headers,
            Some(body.to_string().as_bytes()),
            WAIT,
        );
        let r = r.unwrap();
        assert!(r.ok(), "{path}: {} {}", r.status, r.body);
        r.body
    };
    let pin = |name: &str| post("/profiles", None, json!({ "name": name }))["pin"].as_str().unwrap().to_string();
    let (ann_pin, bob_pin) = (pin("Ann"), pin("Bob"));
    // Ann asks in the Launcher to be Bob's friend.
    let t = post("/presence", None, json!({"name": "Ann", "pin": ann_pin}));
    post("/friends", Some(&format!("Bearer {}", t["token"].as_str().unwrap())), json!({"name": "Bob"}));

    let cfg = Config { identity, beholder, version: "0.12.0".into(), records: Some(records), records_file: None };
    let start = |name: &str, pin: &str| {
        let s = Service::start_as(&cfg, name, pin).unwrap();
        until("online", || s.snapshot().status == Status::Online);
        s
    };
    let (ann, bob) = (start("Ann", &ann_pin), start("Bob", &bob_pin));
    until("the request", || bob.snapshot().requests == ["Ann"]);
    bob.accept_friend("Ann");
    until("friends", || ann.snapshot().friends.iter().any(|f| f.name == "Bob" && f.online));

    // A public lobby: listed, and found by the other.
    ann.set_hosted(Some(Hosted {
        name: "Ann's lobby".into(),
        players: 2,
        capacity: 8,
        code: CODE.into(),
        racing: true,
        addresses: vec!["192.168.1.20:27020".parse().unwrap()],
    }));
    ann.set_playing(Some(Playing { server: server_of(CODE), joinable: true }));
    until("listed", || ann.snapshot().listed.is_some());
    assert_eq!(ann.snapshot().listed, Some(Ok(())));
    bob.refresh_lobbies();
    until("found", || bob.snapshot().lobbies_at > 0);
    let l = bob.snapshot().lobbies;
    assert_eq!(l.len(), 1, "{l:?}");
    assert_eq!((l[0].name.as_str(), l[0].players, l[0].code.as_str(), l[0].racing), ("Ann's lobby", 2, CODE, true));

    // The friend's lobby and the invitation to it.
    until("the friend's lobby", || {
        bob.snapshot().friends.iter().any(|f| f.name == "Ann" && f.lobby.as_deref() == Some(CODE))
    });
    ann.invite("Bob", CODE);
    until("the invitation", || bob.snapshot().invites.iter().any(|i| i.from == "Ann" && i.code == CODE));

    // Bob's token opens this lobby and no other.
    let (token, keys) = (bob.papers().token("R7KQ").unwrap(), ann.papers().keys().unwrap());
    let now = ob_infinity::unix_now();
    assert_eq!(keys.check(&token, &ob_infinity::token::audience("R7KQ"), now).as_deref(), Ok("Bob"));
    assert!(keys.check(&token, &ob_infinity::token::audience("AAAA"), now).is_err());

    // A race is recorded, and the record comes back.
    bob.record(|id| {
        What::Race(Race {
            key: id.into(),
            source: Source::Quick,
            lobby: None,
            mode: "circuit".into(),
            track: 4014,
            reverse: false,
            laps: 2,
            racers: 4,
            own: Own {
                place: 1,
                ended: Ended::Finished,
                time_ms: Some(120_000),
                score: None,
                car: "350Z".into(),
                top_speed: 60.0,
                average_speed: 40.0,
                distance: 4_800.0,
                shifts: 20,
                perfect_shifts: 3,
                drift: None,
            },
            lap_times: vec![Lap { ms: 61_000, place: 2 }, Lap { ms: 59_000, place: 1 }],
            standings: Vec::new(),
        })
    });
    until("the record", || {
        bob.refresh_stats();
        std::thread::sleep(Duration::from_millis(500));
        matches!(bob.snapshot().stats, Some(Ok(s)) if (s.races, s.laps) == (1, 2))
    });

    // The end takes the lobby off the list.
    drop(ann);
    let before = bob.snapshot().lobbies_at;
    bob.refresh_lobbies();
    until("the list again", || bob.snapshot().lobbies_at > before);
    assert!(bob.snapshot().lobbies.is_empty());
}
