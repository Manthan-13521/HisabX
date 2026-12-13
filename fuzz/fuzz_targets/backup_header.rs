#![no_main]

use hisab_desktop_lib::cloud::crypto::read_encrypted_archive_header;
use libfuzzer_sys::fuzz_target;
use std::io::Write;

fuzz_target!(|data: &[u8]| {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(data).unwrap();
    if read_encrypted_archive_header(file.path()).is_ok() {
        assert!(data.starts_with(b"HISABENC"));
        let len = u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
        assert!((1..=65_536).contains(&len));
        assert!(data.len() >= 12 + len + 16);
    }
});
