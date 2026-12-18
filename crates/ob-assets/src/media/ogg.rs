//! A minimal Ogg reader (RFC 3533): the packets of the file's first logical stream, for Ogg Opus (Symphonia's Ogg reader
//! does not map Opus). Pages are read one at a time; nothing is allocated from a length field beyond the format's own
//! limits (a page's body is at most 255 × 255 bytes, a packet at most [`MAX_PACKET`]).

use std::collections::VecDeque;
use std::io::Read;

use super::Res;

/// The longest packet taken (an Opus packet is a few hundred bytes; 1 MiB leaves room for any other stream).
pub const MAX_PACKET: usize = 1 << 20;

/// One packet and, for the last packet that ends on a page, the page's granule position.
#[derive(Debug, Clone, PartialEq)]
pub struct Packet {
    pub data: Vec<u8>,
    /// The granule position of the page the packet ends on, only on the last packet of that page (else -1).
    pub granule: i64,
    /// The page the packet ends on closes the stream (the end-of-stream flag).
    pub last: bool,
}

pub struct Reader<R: Read> {
    r: R,
    serial: Option<u32>,
    partial: Vec<u8>,
    queue: VecDeque<Packet>,
    eof: bool,
}

impl<R: Read> Reader<R> {
    pub fn new(r: R) -> Reader<R> {
        Reader { r, serial: None, partial: Vec::new(), queue: VecDeque::new(), eof: false }
    }

    /// Reads exactly `buf.len()` bytes; `Ok(false)` at a clean end before the first byte, an error when cut short.
    fn fill(&mut self, buf: &mut [u8]) -> Res<bool> {
        let mut got = 0;
        while got < buf.len() {
            match self.r.read(&mut buf[got..]) {
                Ok(0) if got == 0 => return Ok(false),
                Ok(0) => return Err("the Ogg file is cut short".into()),
                Ok(n) => got += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(format!("the Ogg file cannot be read ({e})")),
            }
        }
        Ok(true)
    }

    /// The next page's packets are queued; false at the end of the file.
    fn page(&mut self) -> Res<bool> {
        let mut head = [0u8; 27];
        if !self.fill(&mut head)? {
            return Ok(false);
        }
        if &head[..4] != b"OggS" {
            return Err("not an Ogg page where one was expected".into());
        }
        if head[4] != 0 {
            return Err(format!("Ogg version {}", head[4]));
        }
        let (flags, granule) = (head[5], i64::from_le_bytes(head[6..14].try_into().unwrap()));
        let serial = u32::from_le_bytes(head[14..18].try_into().unwrap());
        let mut segs = vec![0u8; head[26] as usize];
        if !segs.is_empty() && !self.fill(&mut segs)? {
            return Err("the Ogg file is cut short".into());
        }
        let size: usize = segs.iter().map(|&s| s as usize).sum();
        let mut body = vec![0u8; size];
        if size > 0 && !self.fill(&mut body)? {
            return Err("the Ogg file is cut short".into());
        }
        // Only the first logical stream is read (a chained or multiplexed file's other streams are skipped).
        let mine = *self.serial.get_or_insert(serial);
        if serial != mine {
            return Ok(true);
        }
        if flags & 1 == 0 && !self.partial.is_empty() {
            // A page that does not continue the packet the last one left open: that packet was lost.
            self.partial.clear();
        }
        let mut at = 0;
        let mut ended: Vec<Vec<u8>> = Vec::new();
        for &s in &segs {
            let s = s as usize;
            if self.partial.len() + s > MAX_PACKET {
                return Err("an Ogg packet over the size limit".into());
            }
            self.partial.extend_from_slice(&body[at..at + s]);
            at += s;
            if s < 255 {
                ended.push(std::mem::take(&mut self.partial));
            }
        }
        let n = ended.len();
        for (i, data) in ended.into_iter().enumerate() {
            let tail = i + 1 == n;
            self.queue.push_back(Packet { data, granule: if tail { granule } else { -1 }, last: tail && flags & 4 != 0 });
        }
        Ok(true)
    }

    /// The next packet, `None` at the end of the stream.
    pub fn next_packet(&mut self) -> Res<Option<Packet>> {
        loop {
            if let Some(p) = self.queue.pop_front() {
                return Ok(Some(p));
            }
            if self.eof || !self.page()? {
                self.eof = true;
                return Ok(None);
            }
        }
    }
}

/// An Ogg file of `packets` (one page per packet; the last page closes the stream) at `granules`, for tests and tools.
pub fn write(serial: u32, packets: &[(&[u8], i64)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, (p, granule)) in packets.iter().enumerate() {
        let mut flags = 0u8;
        if i == 0 {
            flags |= 2;
        }
        if i + 1 == packets.len() {
            flags |= 4;
        }
        let mut segs = vec![255u8; p.len() / 255];
        segs.push((p.len() % 255) as u8);
        out.extend_from_slice(b"OggS");
        out.extend_from_slice(&[0, flags]);
        out.extend_from_slice(&granule.to_le_bytes());
        out.extend_from_slice(&serial.to_le_bytes());
        out.extend_from_slice(&(i as u32).to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.push(segs.len() as u8);
        out.extend_from_slice(&segs);
        out.extend_from_slice(p);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_come_back_with_their_granules_and_the_last_flag() {
        let big = vec![7u8; 600];
        let bytes = write(1, &[(b"head", 0), (&big, 960), (b"x", 1920)]);
        let mut r = Reader::new(&bytes[..]);
        let a = r.next_packet().unwrap().unwrap();
        assert_eq!((a.data.as_slice(), a.granule, a.last), (&b"head"[..], 0, false));
        let b = r.next_packet().unwrap().unwrap();
        assert_eq!((b.data.len(), b.granule), (600, 960));
        let c = r.next_packet().unwrap().unwrap();
        assert!(c.last && c.granule == 1920);
        assert!(r.next_packet().unwrap().is_none());
    }

    #[test]
    fn a_cut_or_foreign_file_is_an_error_not_a_panic() {
        let bytes = write(1, &[(b"head", 0), (b"more", 10)]);
        for cut in 1..bytes.len() {
            let mut r = Reader::new(&bytes[..cut]);
            while let Ok(Some(_)) = r.next_packet() {}
        }
        assert!(Reader::new(&b"not ogg at all, but long enough to hold a page header........"[..]).next_packet().is_err());
        // Other streams' pages are skipped.
        let mut two = write(1, &[(b"a", 0)]);
        two.extend(write(2, &[(b"b", 0)]));
        let mut r = Reader::new(&two[..]);
        assert_eq!(r.next_packet().unwrap().unwrap().data, b"a");
        assert!(r.next_packet().unwrap().is_none());
    }
}
