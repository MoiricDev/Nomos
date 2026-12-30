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

/// Reads all remaining bytes from `file` into `out` using `preadv2` with
/// `RWF_DONTCACHE` on Linux, retrying without the flag if the kernel or
/// filesystem returns `EOPNOTSUPP`, `EINVAL`, or `ENOSYS`.
pub fn read_all_dontcache(file: &mut File, out: &mut Vec<u8>) -> io::Result<bool> {
    #[cfg(all(target_os = "linux", not(target_os = "android")))]
    {
        const CHUNK_BYTES: usize = 64 * 1024;
        let flags = ReadWriteFlags::from_bits_retain(RWF_DONTCACHE_BIT);
        let mut offset = 0u64;
        let mut scratch = vec![0u8; CHUNK_BYTES];
        let mut dontcache_supported = true;
        loop {
            let read_res = if dontcache_supported {
                let mut iov = [IoSliceMut::new(&mut scratch)];
                match preadv2(file.as_fd(), &mut iov, offset, flags) {
                    Ok(n) => Ok(n),
                    Err(Errno::OPNOTSUPP) | Err(Errno::INVAL) | Err(Errno::NOSYS) => {
                        dontcache_supported = false;
                        preadv2(file.as_fd(), &mut iov, offset, ReadWriteFlags::empty())
                    }
                    Err(e) => Err(e),
                }
            } else {
                let mut iov = [IoSliceMut::new(&mut scratch)];
                preadv2(file.as_fd(), &mut iov, offset, ReadWriteFlags::empty())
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
        let flags = ReadWriteFlags::from_bits_retain(RWF_DONTCACHE_BIT);
        let mut cur_off = offset;
        let mut pos = 0usize;
        let mut dontcache_supported = true;
        while pos < bytes.len() {
            let iov = [IoSlice::new(&bytes[pos..])];
            let write_res = if dontcache_supported {
                match pwritev2(file.as_fd(), &iov, cur_off, flags) {
                    Ok(n) => Ok(n),
                    Err(Errno::OPNOTSUPP) | Err(Errno::INVAL) | Err(Errno::NOSYS) => {
                        dontcache_supported = false;
                        pwritev2(file.as_fd(), &iov, cur_off, ReadWriteFlags::empty())
                    }
                    Err(e) => Err(e),
                }
            } else {
                pwritev2(file.as_fd(), &iov, cur_off, ReadWriteFlags::empty())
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
    #[cfg(not(all(target_os = "linux", not(target_os = "android"))))]
    {
        let _ = offset;
        file.write_all(bytes)?;
        Ok(false)
    }
}
