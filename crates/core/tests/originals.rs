use flate2::{Compression, GzBuilder};
use math_bank_core::originals::{
    OriginalError, OriginalMetadata, read_original, store_original, verify_original,
};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::Path;

const RAW: &[u8] = b"%PDF-1.7\r\noriginal bytes\0\xff\xfe\n%%EOF\r\n";

fn metadata(raw: &[u8]) -> OriginalMetadata {
    let sha256 = hex::encode(Sha256::digest(raw));
    OriginalMetadata {
        stored_file: format!("originals/{sha256}.pdf.gz"),
        sha256,
        size: raw.len() as u64,
    }
}

fn gzip(raw: &[u8]) -> Vec<u8> {
    let mut encoder = GzBuilder::new()
        .mtime(0)
        .write(Vec::new(), Compression::new(9));
    encoder.write_all(raw).unwrap();
    encoder.finish().unwrap()
}

#[test]
fn preserves_original_bytes_and_repeated_storage_never_rewrites_existing_file() {
    let directory = tempfile::tempdir().unwrap();
    let workspace = directory.path().join("独立 原稿工作区");
    let saved = store_original(&workspace, RAW).unwrap();
    assert_eq!(saved, metadata(RAW));
    assert_eq!(read_original(&workspace, &saved, 1024).unwrap(), RAW);
    verify_original(&workspace, &saved, 1024).unwrap();
    assert!(!workspace.join("bank.sqlite3").exists());
    let target = workspace.join(&saved.stored_file);
    let compressed = std::fs::read(&target).unwrap();
    assert_eq!(&compressed[..3], b"\x1f\x8b\x08");
    assert_eq!(&compressed[4..8], &[0, 0, 0, 0]);
    assert_eq!(compressed[9], 255);
    assert_eq!(store_original(&workspace, RAW).unwrap(), saved);
    assert_eq!(std::fs::read(&target).unwrap(), compressed);
    let other_workspace = directory.path().join("另一个工作区");
    let other = store_original(&other_workspace, RAW).unwrap();
    assert_eq!(
        std::fs::read(other_workspace.join(other.stored_file)).unwrap(),
        compressed
    );
    let merged = serde_json::json!({"id":"stable-original","title":"原稿","lesson_ids":["lesson1"],
        "sha256":saved.sha256,"size":saved.size,"stored_file":saved.stored_file});
    let extracted: OriginalMetadata = serde_json::from_value(merged).unwrap();
    assert_eq!(
        read_original(&workspace, &extracted, RAW.len() as u64).unwrap(),
        RAW
    );
}

#[test]
fn validates_metadata_and_explicit_read_limits_before_opening_any_path() {
    let directory = tempfile::tempdir().unwrap();
    let workspace = directory.path().join("尚不存在");
    let expected = metadata(RAW);
    for digest in [
        "A".repeat(64),
        "a".repeat(63),
        "../".repeat(22),
        "ａ".repeat(64),
    ] {
        let mut invalid = expected.clone();
        invalid.sha256 = digest;
        assert!(matches!(
            read_original(&workspace, &invalid, 1024),
            Err(OriginalError::InvalidMetadata)
        ));
    }
    for stored_file in [
        "../outside.pdf.gz".to_owned(),
        format!("originals\\{}.pdf.gz", expected.sha256),
        format!("/originals/{}.pdf.gz", expected.sha256),
        format!("originals/{}.pdf", expected.sha256),
    ] {
        let mut invalid = expected.clone();
        invalid.stored_file = stored_file;
        assert!(matches!(
            read_original(&workspace, &invalid, 1024),
            Err(OriginalError::InvalidStoredPath)
        ));
    }
    for size in [0, u64::MAX] {
        let mut invalid = expected.clone();
        invalid.size = size;
        assert!(matches!(
            read_original(&workspace, &invalid, u64::MAX),
            Err(OriginalError::InvalidMetadata)
        ));
    }
    assert!(matches!(
        read_original(&workspace, &expected, expected.size - 1),
        Err(OriginalError::SizeLimit { .. })
    ));
    assert!(matches!(
        store_original(&workspace, b"not a PDF"),
        Err(OriginalError::InvalidPdfHeader)
    ));
    assert!(matches!(
        store_original(Path::new("relative"), RAW),
        Err(OriginalError::InvalidWorkspace)
    ));
    assert!(matches!(
        store_original(&workspace.join(".."), RAW),
        Err(OriginalError::InvalidWorkspace)
    ));
    assert!(!workspace.exists());
}

#[test]
fn rejects_corrupt_gzip_and_existing_different_bytes_without_overwriting() {
    let directory = tempfile::tempdir().unwrap();
    let saved = store_original(directory.path(), RAW).unwrap();
    let target = directory.path().join(&saved.stored_file);
    let valid = std::fs::read(&target).unwrap();
    let mut bad_crc = valid.clone();
    let crc_index = bad_crc.len() - 8;
    bad_crc[crc_index] ^= 0xff;
    for broken in [
        b"not gzip".to_vec(),
        valid[..valid.len() - 3].to_vec(),
        bad_crc,
    ] {
        std::fs::write(&target, &broken).unwrap();
        assert!(matches!(
            read_original(directory.path(), &saved, 1024),
            Err(OriginalError::CorruptGzip(_))
        ));
        assert!(store_original(directory.path(), RAW).is_err());
        assert!(matches!(
            verify_original(directory.path(), &saved, 1024),
            Err(OriginalError::CorruptGzip(_))
        ));
        assert_eq!(std::fs::read(&target).unwrap(), broken);
    }
    let mut other_raw = RAW.to_vec();
    other_raw[12] ^= 1;
    let other_gzip = gzip(&other_raw);
    std::fs::write(&target, &other_gzip).unwrap();
    assert!(matches!(
        read_original(directory.path(), &saved, 1024),
        Err(OriginalError::HashMismatch)
    ));
    assert!(store_original(directory.path(), RAW).is_err());
    assert_eq!(std::fs::read(&target).unwrap(), other_gzip);
}

#[test]
fn rejects_excess_expansion_after_reading_only_declared_size_plus_one() {
    let directory = tempfile::tempdir().unwrap();
    let saved = store_original(directory.path(), RAW).unwrap();
    let target = directory.path().join(&saved.stored_file);
    let mut oversized = RAW.to_vec();
    oversized.resize(8 * 1024 * 1024, b'0');
    std::fs::write(&target, gzip(&oversized)).unwrap();
    assert!(
        matches!(read_original(directory.path(), &saved, 1024), Err(OriginalError::SizeMismatch { expected, actual }) if expected == saved.size && actual == saved.size + 1)
    );
    assert!(
        matches!(verify_original(directory.path(), &saved, 1024), Err(OriginalError::SizeMismatch { expected, actual }) if expected == saved.size && actual == saved.size + 1)
    );
    let mut members = gzip(RAW);
    members.extend(gzip(b"extra member"));
    std::fs::write(&target, members).unwrap();
    assert!(
        matches!(read_original(directory.path(), &saved, 1024), Err(OriginalError::SizeMismatch { expected, actual }) if expected == saved.size && actual == saved.size + 1)
    );
    std::fs::write(&target, gzip(&RAW[..RAW.len() - 1])).unwrap();
    assert!(
        matches!(read_original(directory.path(), &saved, 1024), Err(OriginalError::SizeMismatch { expected, actual }) if expected == saved.size && actual == saved.size - 1)
    );
}

#[cfg(windows)]
fn link_directory(link: &Path, target: &Path) {
    use std::os::windows::process::CommandExt;
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", "New-Item -ItemType Junction -Path $env:MATH_BANK_TEST_LINK -Target $env:MATH_BANK_TEST_TARGET -ErrorAction Stop | Out-Null"])
        .env("MATH_BANK_TEST_LINK", link)
        .env("MATH_BANK_TEST_TARGET", target)
        .creation_flags(0x08000000)
        .output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(unix)]
fn link_directory(link: &Path, target: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

fn unlink_directory(link: &Path) {
    #[cfg(windows)]
    std::fs::remove_dir(link).unwrap();
    #[cfg(unix)]
    std::fs::remove_file(link).unwrap();
}

#[cfg(any(unix, windows))]
#[test]
fn rejects_linked_workspace_originals_directory_and_final_file_path() {
    let directory = tempfile::tempdir().unwrap();
    let outside = directory.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    let marker = outside.join("never change.txt");
    std::fs::write(&marker, b"untouched").unwrap();
    let workspace_link = directory.path().join("workspace-link");
    link_directory(&workspace_link, &outside);
    assert!(matches!(
        store_original(&workspace_link, RAW),
        Err(OriginalError::UnsafePath(_))
    ));
    assert!(matches!(
        read_original(&workspace_link, &metadata(RAW), 1024),
        Err(OriginalError::UnsafePath(_))
    ));
    unlink_directory(&workspace_link);
    let workspace = directory.path().join("workspace");
    std::fs::create_dir(&workspace).unwrap();
    let originals_link = workspace.join("originals");
    link_directory(&originals_link, &outside);
    assert!(matches!(
        store_original(&workspace, RAW),
        Err(OriginalError::UnsafePath(_))
    ));
    assert!(matches!(
        read_original(&workspace, &metadata(RAW), 1024),
        Err(OriginalError::UnsafePath(_))
    ));
    unlink_directory(&originals_link);
    std::fs::create_dir(&originals_link).unwrap();
    let file_link = workspace.join(metadata(RAW).stored_file);
    link_directory(&file_link, &outside);
    assert!(matches!(
        store_original(&workspace, RAW),
        Err(OriginalError::UnsafePath(_))
    ));
    assert!(matches!(
        read_original(&workspace, &metadata(RAW), 1024),
        Err(OriginalError::UnsafePath(_))
    ));
    unlink_directory(&file_link);
    assert_eq!(std::fs::read(&marker).unwrap(), b"untouched");
    assert!(!outside.join("originals").exists());
}
