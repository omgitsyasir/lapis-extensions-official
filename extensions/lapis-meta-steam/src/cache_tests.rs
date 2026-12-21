use std::cell::Cell;
use std::time::{Instant, SystemTime};

use super::*;
use crate::http::{Options, Response, Transport, TransportError};

/// Counts the requests; every answer is `[1]`.
#[derive(Default)]
struct Counting(Cell<usize>);

impl Transport for Counting {
    fn get(&self, _: &str, _: Options) -> Result<Response, TransportError> {
        self.0.set(self.0.get() + 1);
        Ok(Response {
            status: 200,
            body: b"[1]".to_vec(),
            ..Response::default()
        })
    }

    fn head(&self, _: &str, _: Options) -> Result<u16, TransportError> {
        Ok(200)
    }
}

/// Time that is moved by hand.
struct Moved {
    start: Instant,
    seconds: Cell<u64>,
}

impl Clock for Moved {
    fn now(&self) -> Instant {
        self.start
    }

    fn sleep(&self, _: Duration) {}

    fn wall(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(self.seconds.get())
    }
}

fn clock(seconds: u64) -> Moved {
    Moved {
        start: Instant::now(),
        seconds: Cell::new(seconds),
    }
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lapis-cache-unit-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Asks twice, `later` seconds apart, with a new cache each time; how many requests were made.
fn requests(name: &str, ttl: Duration, later: u64) -> usize {
    let dir = folder(name);
    let (transport, clock) = (Counting::default(), clock(1_000_000));
    let url = "https://example.test/a";
    for step in [0, later] {
        clock.seconds.set(1_000_000 + step);
        let client = Client::new(&transport, &clock);
        let got: Vec<u8> = Cache::new(&dir, &clock)
            .get_json(&client, url, ttl)
            .unwrap();
        assert_eq!(got, [1]);
    }
    let _ = fs::remove_dir_all(&dir);
    transport.0.get()
}

#[test]
fn the_key_is_fnv_1a_64_of_the_url() {
    assert_eq!(fnv1a(""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a("a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(file_name("foobar"), "85944171f73967e8.json");
}

#[test]
fn an_entry_lives_for_less_than_its_time() {
    let ttl = Duration::from_secs(100);
    assert_eq!(requests("ttl-inside", ttl, 99), 1);
    assert_eq!(requests("ttl-edge", ttl, 100), 2);
    assert_eq!(requests("ttl-after", ttl, 5000), 2);
}

#[test]
fn memory_answers_when_the_folder_cannot_be_written() {
    let dir = folder("memo");
    fs::write(dir.join("cache"), "in the way").unwrap();
    let (transport, clock) = (Counting::default(), clock(5));
    let client = Client::new(&transport, &clock);
    let cache = Cache::new(&dir, &clock);
    let ttl = Duration::from_secs(1);
    for _ in 0..3 {
        let got: Vec<u8> = cache
            .get_json(&client, "https://example.test/b", ttl)
            .unwrap();
        assert_eq!(got, [1]);
    }
    assert_eq!(transport.0.get(), 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_body_that_is_not_text_is_not_kept() {
    let dir = folder("binary");
    let clock = clock(9);
    let cache = Cache::new(&dir, &clock);
    cache.store("https://example.test/c", vec![0xff, 0xfe]);
    assert!(!dir.join("cache").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Kept {
    kept: u32,
    #[serde(default, skip_serializing)]
    dropped: u32,
}

#[test]
fn a_loaded_answer_is_kept_as_read() {
    let dir = folder("load");
    let clock = clock(50);
    let key = "pics://appinfo/1";
    let ttl = Duration::from_secs(60);

    let failing = Cache::new(&dir, &clock).get_or_load::<Kept, ()>(key, ttl, || Err(()));
    assert_eq!(failing, Err(()));
    assert!(!dir.join("cache").join(file_name(key)).exists());

    let asked = Cell::new(0);
    let load = || -> Result<Kept, ()> {
        asked.set(asked.get() + 1);
        Ok(Kept {
            kept: 1,
            dropped: 2,
        })
    };
    let got = Cache::new(&dir, &clock).get_or_load(key, ttl, load);
    assert_eq!(
        got,
        Ok(Kept {
            kept: 1,
            dropped: 2
        })
    );
    let file = fs::read_to_string(dir.join("cache").join(file_name(key))).unwrap();
    assert!(file.contains("kept") && !file.contains("dropped"), "{file}");

    let got = Cache::new(&dir, &clock).get_or_load(key, ttl, load);
    assert_eq!(
        got,
        Ok(Kept {
            kept: 1,
            dropped: 0
        })
    );
    assert_eq!(asked.get(), 1);
    let _ = fs::remove_dir_all(&dir);
}
