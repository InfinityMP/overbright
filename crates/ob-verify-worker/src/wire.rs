//! What crosses the pipes between the server and a worker process: one request on the worker's stdin (the limits, the
//! gameplay settings the run is verified under and the run's bytes), one answer on its stdout (the report and the sandbox layers it ran under). Both are framed with a
//! magic word, a version and a length, and both sides read with a cap, so a broken or hostile peer costs at most the
//! cap and a plain error.
use ob_verify::{Limits, Report};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

/// The request's magic word.
pub const REQUEST: &[u8; 4] = b"OBVQ";
/// The answer's magic word.
pub const ANSWER: &[u8; 4] = b"OBVA";
/// The pipe protocol's version (both words).
pub const VERSION: u8 = 2;
/// The largest limits block a worker reads.
const MAX_LIMITS: u64 = 1024;
/// The largest run a worker reads, whatever its limits say (the verifier's own default is 64 MiB).
pub const MAX_RUN: u64 = 256 << 20;

/// What a worker answers: the verifier's report and the sandbox layers it ran under (in words, for the operator's
/// log: `landlock: files and network`, `seccomp: allowlist`, or what was missing).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub report: Report,
    pub sandbox: Vec<String>,
}

/// The request's head block: the verifier's limits and the gameplay settings the run is verified under (as a run's
/// `settings=` words them; empty: all native). Both come from the server, never from the run: the server has checked
/// that the run's `settings=` is the trial's before it asks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Job {
    limits: Limits,
    settings: String,
}

/// The most bytes of settings words a request carries.
pub const MAX_SETTINGS: usize = 120;

/// Writes the request with all-native settings ([`write_request_with`]).
pub fn write_request(w: &mut impl Write, limits: &Limits, run: &[u8]) -> std::io::Result<()> {
    write_request_with(w, limits, "", run)
}

/// Writes the request: magic, version, the head block (the limits and the settings; postcard, u32 length), the run
/// (u64 length) and its bytes.
pub fn write_request_with(w: &mut impl Write, limits: &Limits, settings: &str, run: &[u8]) -> std::io::Result<()> {
    if settings.len() > MAX_SETTINGS {
        return Err(std::io::Error::other("settings too long"));
    }
    let l = postcard::to_stdvec(&Job { limits: *limits, settings: settings.into() }).map_err(std::io::Error::other)?;
    w.write_all(REQUEST)?;
    w.write_all(&[VERSION])?;
    w.write_all(&(l.len() as u32).to_le_bytes())?;
    w.write_all(&l)?;
    w.write_all(&(run.len() as u64).to_le_bytes())?;
    w.write_all(run)?;
    w.flush()
}

/// A request's head, read before its run: the limits, the settings and the run's length.
pub struct RequestHead {
    pub limits: Limits,
    /// The gameplay settings the run is verified under (empty: all native).
    pub settings: String,
    pub run_len: u64,
}

/// Reads a request's head (magic, version, limits, the run's length), refusing anything else in words.
pub fn read_request_head(r: &mut impl Read) -> Result<RequestHead, String> {
    let mut head = [0u8; 9];
    r.read_exact(&mut head).map_err(|e| format!("the request has no head: {e}"))?;
    if &head[..4] != REQUEST || head[4] != VERSION {
        return Err("not a verify request of this version".into());
    }
    let n = u32::from_le_bytes(head[5..9].try_into().unwrap()) as u64;
    if n > MAX_LIMITS {
        return Err(format!("the request's limits block is {n} bytes"));
    }
    let mut l = vec![0u8; n as usize];
    r.read_exact(&mut l).map_err(|e| format!("the request's limits are cut short: {e}"))?;
    let job: Job = postcard::from_bytes(&l).map_err(|e| format!("the request's limits are not readable: {e}"))?;
    if job.settings.len() > MAX_SETTINGS
        || !job.settings.bytes().all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'+' | b'-'))
    {
        return Err("the request's settings are not settings words".into());
    }
    let mut len = [0u8; 8];
    r.read_exact(&mut len).map_err(|e| format!("the request has no run length: {e}"))?;
    Ok(RequestHead { limits: job.limits, settings: job.settings, run_len: u64::from_le_bytes(len) })
}

/// Reads a run of `len` bytes (the caller has checked `len` against its caps).
pub fn read_run(r: &mut impl Read, len: u64) -> Result<Vec<u8>, String> {
    let mut run = Vec::new();
    r.take(len).read_to_end(&mut run).map_err(|e| format!("the run could not be read: {e}"))?;
    if run.len() as u64 != len {
        return Err(format!("the run is cut short: {} of {len} bytes", run.len()));
    }
    Ok(run)
}

/// Writes an answer: magic, version, u32 length, postcard body.
pub fn write_answer(w: &mut impl Write, a: &Answer) -> std::io::Result<()> {
    let body = postcard::to_stdvec(a).map_err(std::io::Error::other)?;
    w.write_all(ANSWER)?;
    w.write_all(&[VERSION])?;
    w.write_all(&(body.len() as u32).to_le_bytes())?;
    w.write_all(&body)?;
    w.flush()
}

/// Reads an answer from all the bytes a worker wrote: exactly one frame, nothing after it.
pub fn read_answer(bytes: &[u8]) -> Result<Answer, String> {
    if bytes.len() < 9 || &bytes[..4] != ANSWER || bytes[4] != VERSION {
        return Err(format!("not a worker answer of this version ({} bytes)", bytes.len()));
    }
    let n = u32::from_le_bytes(bytes[5..9].try_into().unwrap()) as usize;
    if bytes.len() - 9 != n {
        return Err(format!("the answer says {n} bytes and has {}", bytes.len() - 9));
    }
    postcard::from_bytes(&bytes[9..]).map_err(|e| format!("the answer is not readable: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_verify::{Refusal, Verdict};

    #[test]
    fn a_request_and_an_answer_round_trip() {
        let limits = Limits { max_seconds: None, ..Limits::default() };
        let mut buf = Vec::new();
        write_request(&mut buf, &limits, b"OBSIM 1\n").unwrap();
        let mut r = &buf[..];
        let head = read_request_head(&mut r).unwrap();
        assert_eq!(head.limits, limits);
        assert_eq!(read_run(&mut r, head.run_len).unwrap(), b"OBSIM 1\n");
        assert!(r.is_empty());
        assert_eq!(head.settings, "");
        let mut buf = Vec::new();
        write_request_with(&mut buf, &limits, "free-purge", b"OBSIM 1\n").unwrap();
        let head = read_request_head(&mut &buf[..]).unwrap();
        assert_eq!(head.settings, "free-purge");
        assert!(write_request_with(&mut Vec::new(), &limits, &"x".repeat(MAX_SETTINGS + 1), b"").is_err());

        let a =
            Answer { report: Report::refused(Refusal::Limit("x".into())), sandbox: vec!["seccomp: allowlist".into()] };
        let mut out = Vec::new();
        write_answer(&mut out, &a).unwrap();
        assert_eq!(read_answer(&out).unwrap(), a);
        assert!(matches!(read_answer(&out).unwrap().report.verdict, Verdict::Refused(_)));
    }

    #[test]
    fn broken_frames_are_refused_in_words() {
        assert!(read_answer(b"").is_err());
        assert!(read_answer(b"OBVA\x01\xff\xff\xff\xff").is_err());
        assert!(read_answer(b"OBVA\x02\x00\x00\x00\x00").is_err());
        let mut out = Vec::new();
        write_answer(&mut out, &Answer { report: Report::refused(Refusal::Data), sandbox: vec![] }).unwrap();
        out.push(0);
        assert!(read_answer(&out).is_err(), "a byte after the frame");
        assert!(read_request_head(&mut &b"OBVQ\x01\xff\xff\x00\x00"[..]).is_err(), "a huge limits block");
        assert!(read_request_head(&mut &b"GET / HTTP/1.1\r\n"[..]).is_err());
        assert!(read_run(&mut &b"abc"[..], 10).is_err(), "a cut run");
        // Every prefix of a good request fails in words, never panics.
        let mut buf = Vec::new();
        write_request(&mut buf, &Limits::default(), b"OBSIM").unwrap();
        for cut in 0..buf.len() {
            let mut r = &buf[..cut];
            if let Ok(h) = read_request_head(&mut r) {
                assert!(read_run(&mut r, h.run_len).is_err());
            }
        }
    }
}
