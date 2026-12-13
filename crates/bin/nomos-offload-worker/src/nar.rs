//! Streaming deterministic `nix-archive-1` (`NAR`) serializer with SHA-256 digesting.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use nomos_core::offload::nar::encode_nixbase32_sha256;
use sha2::{Digest as Sha256Digest, Sha256};

const NAR_MAGIC: &[u8] = b"nix-archive-1";
const IO_CHUNK_BYTES: usize = 64 * 1024;
const ZERO_PAD: [u8; 8] = [0u8; 8];

/// SHA-256 digest and byte size of a serialized `nix-archive-1` stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NarDigest {
    /// Raw 256-bit SHA-256 digest of the uncompressed NAR stream.
    pub sha256: [u8; 32],
    /// Nixbase32-encoded digest (`52` characters, matching `nix-hash --type sha256 --base32`).
    pub nixbase32: String,
    /// Formatted `"sha256:<52-char-nixbase32>"` digest string.
    pub nar_hash: String,
    /// Total uncompressed NAR byte length.
    pub nar_size: u64,
}

struct HashingWriter<'a, W> {
    inner: &'a mut W,
    hasher: Sha256,
    bytes_written: u64,
}

impl<'a, W: Write> HashingWriter<'a, W> {
    fn new(inner: &'a mut W) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
            bytes_written: 0,
        }
    }

    fn finish(self) -> NarDigest {
        let raw = self.hasher.finalize();
        let mut sha256 = [0u8; 32];
        sha256.copy_from_slice(&raw);
        let encoded = encode_nixbase32_sha256(&sha256);
        let nixbase32 = String::from_utf8_lossy(&encoded).into_owned();
        let nar_hash = format!("sha256:{nixbase32}");
        NarDigest {
            sha256,
            nixbase32,
            nar_hash,
            nar_size: self.bytes_written,
        }
    }
}

impl<W: Write> Write for HashingWriter<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.hasher.update(&buf[..written]);
        self.bytes_written = self.bytes_written.saturating_add(written as u64);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn write_nar_bytes<W: Write>(writer: &mut W, bytes: &[u8]) -> io::Result<()> {
    let len = bytes.len() as u64;
    writer.write_all(&len.to_le_bytes())?;
    writer.write_all(bytes)?;
    let rem = bytes.len() % 8;
    if rem != 0 {
        writer.write_all(&ZERO_PAD[..8 - rem])?;
    }
    Ok(())
}

fn dump_node<W: Write>(path: &Path, writer: &mut W) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    write_nar_bytes(writer, b"(")?;
    write_nar_bytes(writer, b"type")?;

    let file_type = meta.file_type();
    if file_type.is_symlink() {
        write_nar_bytes(writer, b"symlink")?;
        write_nar_bytes(writer, b"target")?;
        let target = fs::read_link(path)?;
        write_nar_bytes(writer, target.as_os_str().as_bytes())?;
    } else if file_type.is_file() {
        write_nar_bytes(writer, b"regular")?;
        if meta.permissions().mode() & 0o111 != 0 {
            write_nar_bytes(writer, b"executable")?;
            write_nar_bytes(writer, b"")?;
        }
        write_nar_bytes(writer, b"contents")?;
        let file_len = meta.len();
        writer.write_all(&file_len.to_le_bytes())?;
        let mut file = File::open(path)?;
        let mut buf = vec![0u8; IO_CHUNK_BYTES];
        let mut copied = 0u64;
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            writer.write_all(&buf[..n])?;
            copied = copied.saturating_add(n as u64);
        }
        if copied != file_len {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                format!(
                    "file `{}` size changed during NAR dump (expected {file_len}, read {copied})",
                    path.display()
                ),
            ));
        }
        let rem = (file_len % 8) as usize;
        if rem != 0 {
            writer.write_all(&ZERO_PAD[..8 - rem])?;
        }
    } else if file_type.is_dir() {
        write_nar_bytes(writer, b"directory")?;
        let mut entries: Vec<(Vec<u8>, PathBuf)> = Vec::new();
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let name = entry.file_name().as_bytes().to_vec();
            entries.push((name, entry.path()));
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, child_path) in entries {
            write_nar_bytes(writer, b"entry")?;
            write_nar_bytes(writer, b"(")?;
            write_nar_bytes(writer, b"name")?;
            write_nar_bytes(writer, &name)?;
            write_nar_bytes(writer, b"node")?;
            dump_node(&child_path, writer)?;
            write_nar_bytes(writer, b")")?;
        }
    } else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("unsupported filesystem node type at `{}`", path.display()),
        ));
    }

    write_nar_bytes(writer, b")")?;
    Ok(())
}

/// Serializes `path` into deterministic `nix-archive-1` (`NAR`) format, streaming
/// bytes to `writer` and returning the SHA-256 [`NarDigest`].
///
/// Supports regular files (with executable bit `+x`), symlinks, and lexicographically
/// sorted directories.
///
/// Complexity: $O(B + E \log E)$ time and $O(E + D)$ auxiliary space, where $B$ is total
/// file content bytes, $E$ is directory entry count, and $D$ is directory depth.
pub fn dump_path_to_nar<W: Write>(path: &Path, writer: &mut W) -> io::Result<NarDigest> {
    let mut hashing = HashingWriter::new(writer);
    write_nar_bytes(&mut hashing, NAR_MAGIC)?;
    dump_node(path, &mut hashing)?;
    hashing.flush()?;
    Ok(hashing.finish())
}
