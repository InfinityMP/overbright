//! Open media files from mod packs: sounds and speech lines in WAV, FLAC, Ogg Vorbis, Ogg Opus or MP3 ([`audio`]),
//! and replacement movies in AV1 inside IVF, WebM or Matroska files ([`container`], [`av1`], [`player`]) with their
//! soundtracks. Docs: docs/modding/replacement-movies.md, docs/modding/pack-sounds.md.
//!
//! A pack's files are another person's: every reader here reads through [`Limits`], takes no count or length field of
//! a file for an allocation, answers an error as plain words instead of panicking (the decoders of other crates run
//! under [`guarded`], so a bug in one means "this file does not play") and leaves the game's own media alone.

pub mod audio;
pub mod container;
pub mod ogg;
pub mod yuv;

#[cfg(feature = "av1")]
pub mod av1;
#[cfg(feature = "av1")]
pub mod player;

/// An error as one plain sentence for the log and the Studio's check.
pub type Res<T> = Result<T, String>;

/// What a file may be before it is refused. The defaults are the ones the game and Studio read with.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The file's size in bytes.
    pub max_file_bytes: u64,
    /// Decoded audio kept whole (a sound, a speech line), in seconds.
    pub max_seconds: f64,
    /// The audio rates read (a file outside them is refused, not resampled blindly).
    pub rate: (u32, u32),
    /// Video width and height, and width × height, in pixels.
    pub max_side: u32,
    pub max_pixels: u64,
    /// One container packet / frame payload, in bytes.
    pub max_packet_bytes: usize,
}

impl Limits {
    /// A sound or a speech line: read whole.
    pub const SOUND: Limits = Limits {
        max_file_bytes: 256 << 20,
        max_seconds: 600.0,
        rate: (8_000, 192_000),
        max_side: 0,
        max_pixels: 0,
        max_packet_bytes: 4 << 20,
    };
    /// A movie file: read as a stream, never whole.
    pub const MOVIE: Limits = Limits {
        max_file_bytes: 8 << 30,
        max_seconds: 4.0 * 3600.0,
        rate: (8_000, 192_000),
        max_side: 8192,
        max_pixels: 8192 * 4608,
        max_packet_bytes: 64 << 20,
    };
}

/// How many panics [`guarded`] has caught in this process (the tests assert none for the files they feed it).
pub static CAUGHT_PANICS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

std::thread_local! {
    static CAUGHT_HERE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many panics [`guarded`] has caught on the calling thread. A test whose decoding runs on its own thread uses this,
/// not [`CAUGHT_PANICS`], which every test in the process (and every movie thread) raises.
pub fn caught_panics_here() -> usize {
    CAUGHT_HERE.with(|c| c.get())
}

/// Runs `f` so that a panic inside a decoder is an error: the thread's panic hooks stay quiet during it and the
/// result is `Err("...")` naming `what`. Decoders of other crates are not trusted with a malformed file.
pub fn guarded<T>(what: &str, f: impl FnOnce() -> Res<T>) -> Res<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ob_core::platform::guard::enter(f))) {
        Ok(r) => r,
        Err(_) => {
            CAUGHT_PANICS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            CAUGHT_HERE.with(|c| c.set(c.get() + 1));
            Err(format!("{what}: the decoder failed on this file (it is damaged or not valid)"))
        }
    }
}

#[cfg(test)]
mod caught_panic_counter_tests {
    use super::*;

    /// A panic another test (or a movie thread) has caught must not show in this thread's count: the damaged-file
    /// tests compare before/after and ran into the player test's caught Opus panics when they ran in parallel.
    #[test]
    fn a_panic_caught_on_another_thread_is_not_counted_here() {
        let (here, all) = (caught_panics_here(), CAUGHT_PANICS.load(std::sync::atomic::Ordering::Relaxed));
        std::thread::spawn(|| {
            let r: Res<()> = guarded("a test", || panic!("expected: the test makes a decoder panic"));
            assert!(r.is_err());
            assert_eq!(caught_panics_here(), 1);
        })
        .join()
        .unwrap();
        assert_eq!(caught_panics_here(), here);
        assert!(CAUGHT_PANICS.load(std::sync::atomic::Ordering::Relaxed) > all);
    }
}
