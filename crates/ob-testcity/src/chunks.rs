//! A chunk writer with the original's alignment rules (a payload starts on a 16-, or for texture data 128-, byte boundary
//! of the FILE; the gap is `0x11` filler inside a body, or an id-0 chunk between chunks).

/// The file being written; offsets are absolute because the whole file is built in this buffer.
#[derive(Default)]
pub struct Out {
    pub buf: Vec<u8>,
}

/// An open chunk: where its size field is.
#[derive(Clone, Copy)]
pub struct Open(usize);

impl Out {
    pub fn begin(&mut self, id: u32) -> Open {
        self.buf.extend_from_slice(&id.to_le_bytes());
        self.buf.extend_from_slice(&0u32.to_le_bytes());
        Open(self.buf.len() - 4)
    }

    pub fn end(&mut self, at: Open) {
        let size = (self.buf.len() - at.0 - 4) as u32;
        self.buf[at.0..at.0 + 4].copy_from_slice(&size.to_le_bytes());
    }

    /// `0x11` filler inside a body until the next multiple of `align`.
    pub fn align_body(&mut self, align: usize) {
        while self.buf.len() % align != 0 {
            self.buf.push(0x11);
        }
    }

    /// An id-0 filler chunk until the next multiple of `align` (a chunk is at least 8 bytes).
    pub fn align_chunks(&mut self, align: usize) {
        let mut need = (align - self.buf.len() % align) % align;
        if need == 0 {
            return;
        }
        if need < 8 {
            need += align;
        }
        let at = self.begin(0);
        self.buf.resize(self.buf.len() + need - 8, 0x11);
        self.end(at);
    }

    /// A chunk with `body` as it is.
    pub fn leaf(&mut self, id: u32, body: &[u8]) {
        let at = self.begin(id);
        self.buf.extend_from_slice(body);
        self.end(at);
    }

    /// A chunk whose body starts on a 16-byte file boundary (the filler is part of the body).
    pub fn leaf16(&mut self, id: u32, body: &[u8]) {
        let at = self.begin(id);
        self.align_body(16);
        self.buf.extend_from_slice(body);
        self.end(at);
    }
}

pub fn f32s(out: &mut Vec<u8>, values: &[f32]) {
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

pub fn put_u32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

pub fn put_u16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

pub fn put_f32(b: &mut [u8], at: usize, v: f32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}
