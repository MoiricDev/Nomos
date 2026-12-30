//! Uncached block/filesystem streaming (`RWF_DONTCACHE`, Linux 7.3+) and
//! extent pre-allocation helpers using safe `rustix` wrappers.
//!
//! Workspace policy forbids `unsafe`; every syscall goes through `rustix`.

use std::fs::File;
#[cfg(all(target_os = "linux", not(target_os = "android")))]
use std::io::{self, IoSlice, IoSliceMut};
#[cfg(not(all(target_os = "linux", not(target_os = "android"))))]
use std::io::{self, Read, Write};
#[cfg(all(target_os = "linux", not(target_os = "android")))]
use std::os::fd::AsFd;

#[cfg(all(target_os = "linux", not(target_os = "android")))]
use rustix::fs::{FallocateFlags, fallocate};
#[cfg(all(target_os = "linux", not(target_os = "android")))]
use rustix::io::{Errno, ReadWriteFlags, preadv2, pwritev2};

/// Linux `RWF_DONTCACHE` flag (kernel `include/uapi/linux/fs.h`, bit 7).
/// Supported on `iomap`-backed filesystems (`ext4`/`xfs`) and raw block devices
/// (Linux 7.3+), dropping single-use pages on completion without `O_DIRECT`
/// alignment constraints.
#[cfg(all(target_os = "linux", not(target_os = "android")))]
pub const RWF_DONTCACHE_BIT: u32 = 0x80;

/// Pre-allocates contiguous extents for `len` bytes starting at `offset` on
/// filesystems supporting `fallocate(2)` (e.g. `ext4` / `xfs`), falling back
/// silently when unsupported by the underlying filesystem.
pub fn preallocate_extents(file: &File, offset: u64, len: u64) -> io::Result<()> {
    if len == 0 {
        return Ok(());
    }
    #[cfg(all(target_os = "linux", not(target_os = "android")))]
    {
        match fallocate(file.as_fd(), FallocateFlags::KEEP_SIZE, offset, len) {
            Ok(()) | Err(Errno::OPNOTSUPP) | Err(Errno::NOSYS) | Err(Errno::INVAL) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
    #[cfg(not(all(target_os = "linux", not(target_os = "android"))))]
    {
        let _ = (file, offset, len);
        Ok(())
    }
}

#[cfg(all(target_os = "linux", not(target_os = "android")))]
fn read_chunks_with_dontcache<F>(
    out: &mut Vec<u8>,
    chunk_bytes: usize,
    mut op: F,
) -> io::Result<bool>
where
    F: FnMut(&mut [u8], u64, ReadWriteFlags) -> Result<usize, Errno>,
{
    let flags = ReadWriteFlags::from_bits_retain(RWF_DONTCACHE_BIT);
    let mut offset = 0u64;
    let mut scratch = vec![0u8; chunk_bytes];
    let mut dontcache_supported = true;
    loop {
        let read_res = if dontcache_supported {
            match op(&mut scratch, offset, flags) {
                Ok(n) => Ok(n),
                Err(Errno::OPNOTSUPP) | Err(Errno::INVAL) | Err(Errno::NOSYS) => {
                    dontcache_supported = false;
                    op(&mut scratch, offset, ReadWriteFlags::empty())
                }
                Err(e) => Err(e),
            }
        } else {
            op(&mut scratch, offset, ReadWriteFlags::empty())
        };
        match read_res {
            Ok(0) => return Ok(dontcache_supported),
            Ok(n) => {
                out.extend_from_slice(&scratch[..n]);
                offset = offset.saturating_add(n as u64);
            }
            Err(Errno::INTR) => continue,
            Err(e) => return Err(e.into()),
        }
    }
}

#[cfg(all(target_os = "linux", not(target_os = "android")))]
fn write_chunks_with_dontcache<F>(offset: u64, bytes: &[u8], mut op: F) -> io::Result<bool>
where
    F: FnMut(&[u8], u64, ReadWriteFlags) -> Result<usize, Errno>,
{
    let flags = ReadWriteFlags::from_bits_retain(RWF_DONTCACHE_BIT);
    let mut cur_off = offset;
    let mut pos = 0usize;
    let mut dontcache_supported = true;
    while pos < bytes.len() {
        let slice = &bytes[pos..];
        let write_res = if dontcache_supported {
            match op(slice, cur_off, flags) {
                Ok(n) => Ok(n),
                Err(Errno::OPNOTSUPP) | Err(Errno::INVAL) | Err(Errno::NOSYS) => {
                    dontcache_supported = false;
                    op(slice, cur_off, ReadWriteFlags::empty())
                }
                Err(e) => Err(e),
            }
        } else {
            op(slice, cur_off, ReadWriteFlags::empty())
        };
        match write_res {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "pwritev2 wrote 0 bytes",
                ));
            }
            Ok(n) => {
                pos += n;
                cur_off = cur_off.saturating_add(n as u64);
            }
            Err(Errno::INTR) => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(dontcache_supported)
}

/// Reads all remaining bytes from `file` into `out` using `preadv2` with
/// `RWF_DONTCACHE` on Linux, retrying without the flag if the kernel or
/// filesystem returns `EOPNOTSUPP`, `EINVAL`, or `ENOSYS`.
pub fn read_all_dontcache(file: &mut File, out: &mut Vec<u8>) -> io::Result<bool> {
    #[cfg(all(target_os = "linux", not(target_os = "android")))]
    {
        const CHUNK_BYTES: usize = 64 * 1024;
        read_chunks_with_dontcache(out, CHUNK_BYTES, |buf, off, flags| {
            let mut iov = [IoSliceMut::new(buf)];
            preadv2(file.as_fd(), &mut iov, off, flags)
        })
    }
    #[cfg(not(all(target_os = "linux", not(target_os = "android"))))]
    {
        let _ = file.read_to_end(out)?;
        Ok(false)
    }
}

/// Writes all of `bytes` to `file` starting at `offset` using `pwritev2` with
/// `RWF_DONTCACHE` on Linux (`BIO_COMPLETE_IN_TASK` writeback dropbehind),
/// retrying without the flag if unsupported by the kernel or filesystem.
pub fn write_all_dontcache(file: &mut File, offset: u64, bytes: &[u8]) -> io::Result<bool> {
    if bytes.is_empty() {
        return Ok(cfg!(all(target_os = "linux", not(target_os = "android"))));
    }
    #[cfg(all(target_os = "linux", not(target_os = "android")))]
    {
        write_chunks_with_dontcache(offset, bytes, |slice, off, flags| {
            let iov = [IoSlice::new(slice)];
            pwritev2(file.as_fd(), &iov, off, flags)
        })
    }
    #[cfg(not(all(target_os = "linux", not(target_os = "android"))))]
    {
        let _ = offset;
        file.write_all(bytes)?;
        Ok(false)
    }
}

#[cfg(all(test, target_os = "linux", not(target_os = "android")))]
mod tests {
    use super::*;

    #[test]
    fn read_chunks_keeps_dontcache_flag_when_supported() {
        let data = b"abcdef";
        let mut out = Vec::new();
        let mut seen_flags = Vec::new();
        let used = read_chunks_with_dontcache(&mut out, 3, |buf, off, flags| {
            assert!(flags.contains(ReadWriteFlags::from_bits_retain(RWF_DONTCACHE_BIT)));
            seen_flags.push(flags.bits());
            let start = off as usize;
            let n = data.len().saturating_sub(start).min(buf.len());
            buf[..n].copy_from_slice(&data[start..start + n]);
            Ok(n)
        })
        .expect("read supported");
        assert!(used);
        assert_eq!(out, data);
        assert_eq!(seen_flags.len(), 3);
    }

    #[test]
    fn read_chunks_disables_dontcache_flag_on_eopnotsupp() {
        let data = b"abcdef";
        let mut out = Vec::new();
        let mut calls = 0usize;
        let used = read_chunks_with_dontcache(&mut out, 3, |buf, off, flags| {
            calls += 1;
            let has_dc = flags.contains(ReadWriteFlags::from_bits_retain(RWF_DONTCACHE_BIT));
            if has_dc {
                assert_eq!(
                    calls, 1,
                    "RWF_DONTCACHE must not be retried after EOPNOTSUPP"
                );
                return Err(Errno::OPNOTSUPP);
            }
            let start = off as usize;
            let n = data.len().saturating_sub(start).min(buf.len());
            buf[..n].copy_from_slice(&data[start..start + n]);
            Ok(n)
        })
        .expect("read fallback");
        assert!(!used);
        assert_eq!(out, data);
        assert_eq!(calls, 4);
    }

    #[test]
    fn write_chunks_keeps_dontcache_flag_when_supported() {
        let data = b"abcdef";
        let mut written = Vec::new();
        let mut seen_flags = Vec::new();
        let used = write_chunks_with_dontcache(0, data, |slice, _off, flags| {
            assert!(flags.contains(ReadWriteFlags::from_bits_retain(RWF_DONTCACHE_BIT)));
            seen_flags.push(flags.bits());
            let n = slice.len().min(3);
            written.extend_from_slice(&slice[..n]);
            Ok(n)
        })
        .expect("write supported");
        assert!(used);
        assert_eq!(written, data);
        assert_eq!(seen_flags.len(), 2);
    }

    #[test]
    fn write_chunks_disables_dontcache_flag_on_eopnotsupp() {
        let data = b"abcdef";
        let mut written = Vec::new();
        let mut calls = 0usize;
        let used = write_chunks_with_dontcache(0, data, |slice, _off, flags| {
            calls += 1;
            let has_dc = flags.contains(ReadWriteFlags::from_bits_retain(RWF_DONTCACHE_BIT));
            if has_dc {
                assert_eq!(
                    calls, 1,
                    "RWF_DONTCACHE must not be retried after EOPNOTSUPP"
                );
                return Err(Errno::OPNOTSUPP);
            }
            let n = slice.len().min(3);
            written.extend_from_slice(&slice[..n]);
            Ok(n)
        })
        .expect("write fallback");
        assert!(!used);
        assert_eq!(written, data);
        assert_eq!(calls, 3);
    }
}
