//! The streaming sections' type ([`super::track`] reads the table from the original's track file).

#[derive(Clone, Debug)]
pub struct StreamingSection {
    pub name: String,
    pub number: u32,
    /// Byte range in the STREAM file.
    pub file_offset: u32,
    pub size: u32,
}

ob_core::persist!(StreamingSection { name, number, file_offset, size });
