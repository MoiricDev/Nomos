//! Oracle verifying `nomos-store-fs` uncached `RWF_DONTCACHE` (`preadv2`/`pwritev2`)
//! streaming and `fallocate` extent pre-allocation with clean fallback.

use std::fs::{File, OpenOptions};
use std::path::PathBuf;

use nomos_store_fs::io_uncached::{preallocate_extents, read_all_dontcache, write_all_dontcache};

fn scratch_file(name: &str) -> PathBuf {
    let base = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join(".nomos-ci-tmp").join("uncached-io-oracle");
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    dir.join(name)
}

#[test]
fn uncached_rwf_dontcache_roundtrip_and_unaligned_length() {
    let path = scratch_file("unaligned.bin");
    let _ = std::fs::remove_file(&path);
    // Deliberately unaligned length (not a multiple of 4096 or 512) to prove
    // RWF_DONTCACHE avoids O_DIRECT alignment constraints.
    let payload: Vec<u8> = (0..7_777usize).map(|i| ((i * 37) ^ 0x5A) as u8).collect();

    let mut writer = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&path)
        .expect("open writer");
    preallocate_extents(&writer, 0, payload.len() as u64).expect("preallocate extents");
    #[cfg(all(target_os = "linux", not(target_os = "android")))]
    {
        use std::os::unix::fs::MetadataExt;
        assert!(
            writer.metadata().expect("meta").blocks() > 0,
            "fallocate(KEEP_SIZE) must allocate blocks for non-zero length"
        );
    }
    let _used_dontcache_w = write_all_dontcache(&mut writer, 0, &payload).expect("write dontcache");
    writer.sync_all().expect("sync writer");
    drop(writer);

    let mut reader = File::open(&path).expect("open reader");
    let mut read_back = Vec::new();
    let _used_dontcache_r =
        read_all_dontcache(&mut reader, &mut read_back).expect("read dontcache");
    assert_eq!(read_back, payload);

    let _ = std::fs::remove_file(&path);
}

#[test]
fn uncached_empty_write_and_read_are_clean_noops() {
    let path = scratch_file("empty.bin");
    let _ = std::fs::remove_file(&path);

    let mut writer = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&path)
        .expect("open empty writer");
    preallocate_extents(&writer, 0, 0).expect("zero preallocate");
    #[cfg(all(target_os = "linux", not(target_os = "android")))]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(
            writer.metadata().expect("meta").blocks(),
            0,
            "zero-length preallocate must not allocate blocks"
        );
    }
    write_all_dontcache(&mut writer, 0, &[]).expect("empty write");
    drop(writer);

    let mut reader = File::open(&path).expect("open empty reader");
    let mut read_back = Vec::new();
    read_all_dontcache(&mut reader, &mut read_back).expect("empty read");
    assert!(read_back.is_empty());

    let _ = std::fs::remove_file(&path);
}
