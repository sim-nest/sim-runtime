// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Gzip-compressed crate archive for release-install tests.
//!
//! The bytes are a fixture input. Verification reads them through the
//! production archive check.

use std::io::Write;

use flate2::Compression;
use flate2::write::GzEncoder;

pub(crate) fn gzip_tar(name: &str, version: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut tar = Vec::new();
    for (rel, bytes) in files {
        let path = format!("{name}-{version}/{rel}");
        put_file(&mut tar, &path, bytes);
    }
    tar.extend_from_slice(&[0u8; 1024]);
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&tar).expect("gzip");
    encoder.finish().expect("gzip")
}

fn put_file(tar: &mut Vec<u8>, path: &str, bytes: &[u8]) {
    let mut header = [0u8; 512];
    let name = path.as_bytes();
    assert!(name.len() < 100, "fixture path fits in a ustar name");
    header[..name.len()].copy_from_slice(name);
    write_octal(&mut header[100..108], 0o644);
    write_octal(&mut header[108..116], 0);
    write_octal(&mut header[116..124], 0);
    let len = u64::try_from(bytes.len()).expect("fixture len");
    write_octal(&mut header[124..136], len);
    write_octal(&mut header[136..148], 0);
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    finish_checksum(&mut header);
    tar.extend_from_slice(&header);
    tar.extend_from_slice(bytes);
    let pad = (512 - (bytes.len() % 512)) % 512;
    tar.extend(std::iter::repeat_n(0, pad));
}

fn write_octal(dst: &mut [u8], value: u64) {
    let width = dst.len() - 1;
    let text = format!("{value:0width$o}");
    assert_eq!(text.len(), width);
    dst[..width].copy_from_slice(text.as_bytes());
    dst[width] = 0;
}

fn finish_checksum(header: &mut [u8; 512]) {
    header[148..156].fill(b' ');
    let sum: u64 = header.iter().map(|byte| u64::from(*byte)).sum();
    let text = format!("{sum:06o}");
    header[148..154].copy_from_slice(text.as_bytes());
    header[154] = 0;
    header[155] = b' ';
}
