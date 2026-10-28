use math_bank_core::archive::{
    AbsoluteFile, ArchiveError, ArchiveLimits, extract_to_new_directory,
};
use std::io::{Cursor, Write};
use std::path::Path;
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

fn zip_bytes(entries: &[(&str, &[u8])], method: CompressionMethod) -> Vec<u8> {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        archive
            .start_file(
                *name,
                SimpleFileOptions::default().compression_method(method),
            )
            .unwrap();
        archive.write_all(bytes).unwrap();
    }
    archive.finish().unwrap().into_inner()
}

fn positions(bytes: &[u8], signature: &[u8]) -> Vec<usize> {
    bytes
        .windows(signature.len())
        .enumerate()
        .filter_map(|(index, part)| (part == signature).then_some(index))
        .collect()
}

fn number32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn set16(bytes: &mut [u8], offset: usize, value: u16) {
    bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}
fn set32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}
fn set64(bytes: &mut [u8], offset: usize, value: u64) {
    bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn extract(
    bytes: &[u8],
    root: &Path,
    limits: ArchiveLimits,
) -> Result<math_bank_core::archive::ArchiveSummary, ArchiveError> {
    let input_path = root.join("input.zip");
    std::fs::write(&input_path, bytes).unwrap();
    let mut input = AbsoluteFile::open(&input_path).unwrap();
    extract_to_new_directory(&mut input, &root.join("extracted"), limits, || false)
}

#[test]
fn streams_regular_files_with_chinese_spaces_and_exact_boundary_sizes() {
    for method in [CompressionMethod::Stored, CompressionMethod::Deflated] {
        let directory = tempfile::tempdir().unwrap();
        let entries: Vec<(&str, &[u8])> = vec![
            ("目录 一/题目 数据.txt", b"content"),
            ("empty", b""),
            ("plain.bin", b"\0\xff\xfe"),
        ];
        let bytes = zip_bytes(&entries, method);
        let summary = extract(
            &bytes,
            directory.path(),
            ArchiveLimits {
                maximum_expanded_bytes: 10,
                ..ArchiveLimits::course()
            },
        )
        .unwrap();
        assert_eq!(summary.expanded_bytes, 10);
        assert_eq!(summary.files.len(), 3);
        for (name, expected) in entries {
            assert_eq!(
                std::fs::read(directory.path().join("extracted").join(name)).unwrap(),
                expected
            );
        }
        assert_eq!(
            std::fs::read(directory.path().join("input.zip")).unwrap(),
            bytes
        );
    }
    let directory = tempfile::tempdir().unwrap();
    assert_eq!(
        extract(
            &zip_bytes(&[], CompressionMethod::Stored),
            directory.path(),
            ArchiveLimits::course()
        )
        .unwrap()
        .expanded_bytes,
        0
    );
    assert_eq!(
        ArchiveLimits::course().maximum_input_bytes,
        Some(512 * 1024 * 1024)
    );
    assert_eq!(
        ArchiveLimits::course().maximum_expanded_bytes,
        2 * 1024 * 1024 * 1024
    );
    assert_eq!(
        ArchiveLimits::backup().maximum_expanded_bytes,
        4 * 1024 * 1024 * 1024
    );
    assert_eq!(ArchiveLimits::backup().maximum_input_bytes, None);
}

#[test]
fn actual_expansion_cannot_be_hidden_by_forged_sizes_or_prefix_crc() {
    for method in [CompressionMethod::Stored, CompressionMethod::Deflated] {
        let directory = tempfile::tempdir().unwrap();
        let payload = vec![b'x'; 256 * 1024];
        let mut bytes = zip_bytes(&[("payload.bin", &payload)], method);
        let local = positions(&bytes, b"PK\x03\x04")[0];
        let central = positions(&bytes, b"PK\x01\x02")[0];
        set32(&mut bytes, local + 22, 16);
        set32(&mut bytes, central + 24, 16);
        let prefix = zip_bytes(&[("prefix", &payload[..16])], method);
        let prefix_crc = number32(&prefix, positions(&prefix, b"PK\x01\x02")[0] + 16);
        set32(&mut bytes, local + 14, prefix_crc);
        set32(&mut bytes, central + 16, prefix_crc);
        let declared = ZipArchive::new(Cursor::new(&bytes))
            .unwrap()
            .by_index_raw(0)
            .unwrap()
            .size();
        assert_eq!(declared, 16);
        assert!(matches!(
            extract(
                &bytes,
                directory.path(),
                ArchiveLimits {
                    maximum_expanded_bytes: 32,
                    ..ArchiveLimits::course()
                }
            ),
            Err(ArchiveError::ExpandedLimit {
                actual: 33,
                maximum: 32
            })
        ));
        assert!(!directory.path().join("extracted").exists());
        assert_eq!(
            std::fs::read(directory.path().join("input.zip")).unwrap(),
            bytes
        );
    }
    let directory = tempfile::tempdir().unwrap();
    let mut bytes = zip_bytes(
        &[("payload", b"actual full bytes")],
        CompressionMethod::Deflated,
    );
    let local = positions(&bytes, b"PK\x03\x04")[0];
    let central = positions(&bytes, b"PK\x01\x02")[0];
    set32(&mut bytes, local + 22, 1);
    set32(&mut bytes, central + 24, 1);
    assert!(matches!(
        extract(&bytes, directory.path(), ArchiveLimits::course()),
        Err(ArchiveError::EntrySizeMismatch {
            declared: 1,
            actual: 17,
            ..
        })
    ));
    assert!(!directory.path().join("extracted").exists());
}

#[test]
fn raw_duplicates_case_aliases_and_file_directory_conflicts_are_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let mut bytes = zip_bytes(
        &[("a.txt", b"one"), ("b.txt", b"two")],
        CompressionMethod::Deflated,
    );
    for signature in [b"PK\x03\x04", b"PK\x01\x02"] {
        for header in positions(&bytes, signature) {
            let name_start = header + if signature == b"PK\x03\x04" { 30 } else { 46 };
            if &bytes[name_start..name_start + 5] == b"b.txt" {
                bytes[name_start..name_start + 5].copy_from_slice(b"a.txt");
            }
        }
    }
    assert_eq!(ZipArchive::new(Cursor::new(&bytes)).unwrap().len(), 1);
    assert!(matches!(
        extract(&bytes, directory.path(), ArchiveLimits::course()),
        Err(ArchiveError::DuplicatePath(_))
    ));
    assert!(!directory.path().join("extracted").exists());
    for names in [
        ["Name.txt", "name.TXT"],
        ["Folder/a", "folder/b"],
        ["a", "a/b"],
        ["a/b", "a"],
    ] {
        let directory = tempfile::tempdir().unwrap();
        let bytes = zip_bytes(
            &[(names[0], b"one"), (names[1], b"two")],
            CompressionMethod::Stored,
        );
        assert!(matches!(
            extract(&bytes, directory.path(), ArchiveLimits::course()),
            Err(ArchiveError::DuplicatePath(_))
        ));
        assert!(!directory.path().join("extracted").exists());
    }
}

#[test]
fn unsafe_windows_paths_are_rejected_without_creating_output() {
    for name in [
        "../escape",
        "a/../../escape",
        "/absolute",
        "C:/drive",
        "dir\\escape",
        "a:b",
        "NUL.txt",
        "com1",
        "Lpt³.log",
        "tail.",
        "space ",
        "a//b",
        "a/./b",
        "dir/",
        "a?b",
        "a\0b",
        "CON .txt",
    ] {
        let directory = tempfile::tempdir().unwrap();
        let bytes = zip_bytes(&[(name, b"bad")], CompressionMethod::Stored);
        assert!(
            extract(&bytes, directory.path(), ArchiveLimits::course()).is_err(),
            "{name:?}"
        );
        assert!(!directory.path().join("extracted").exists(), "{name:?}");
    }
}

#[test]
fn encrypted_multidisk_symlink_special_files_and_metadata_limits_are_rejected() {
    let base = zip_bytes(&[("file", b"good")], CompressionMethod::Stored);
    let local = positions(&base, b"PK\x03\x04")[0];
    let central = positions(&base, b"PK\x01\x02")[0];
    let ending = positions(&base, b"PK\x05\x06")[0];
    let mut encrypted = base.clone();
    set16(&mut encrypted, local + 6, 1);
    set16(&mut encrypted, central + 8, 1);
    let mut multidisk = base.clone();
    set16(&mut multidisk, ending + 4, 1);
    let mut fifo = base.clone();
    fifo[central + 5] = 3;
    set32(&mut fifo, central + 38, 0o010644 << 16);
    let mut symlink = ZipWriter::new(Cursor::new(Vec::new()));
    symlink
        .add_symlink("link", "../../outside", SimpleFileOptions::default())
        .unwrap();
    let symlink = symlink.finish().unwrap().into_inner();
    for bytes in [encrypted, multidisk, fifo, symlink] {
        let directory = tempfile::tempdir().unwrap();
        assert!(extract(&bytes, directory.path(), ArchiveLimits::course()).is_err());
        assert!(!directory.path().join("extracted").exists());
    }
    for limits in [
        ArchiveLimits {
            maximum_input_bytes: Some(base.len() as u64 - 1),
            ..ArchiveLimits::course()
        },
        ArchiveLimits {
            maximum_entries: 0,
            ..ArchiveLimits::course()
        },
        ArchiveLimits {
            maximum_directory_bytes: 1,
            ..ArchiveLimits::course()
        },
        ArchiveLimits {
            maximum_name_bytes: 1,
            ..ArchiveLimits::course()
        },
        ArchiveLimits {
            maximum_path_depth: 0,
            ..ArchiveLimits::course()
        },
        ArchiveLimits {
            maximum_path_index_bytes: 1,
            ..ArchiveLimits::course()
        },
    ] {
        let directory = tempfile::tempdir().unwrap();
        assert!(extract(&base, directory.path(), limits).is_err());
        assert!(!directory.path().join("extracted").exists());
    }
}

fn appended_archive(prefix: &[u8], mut suffix: Vec<u8>) -> Vec<u8> {
    let central = positions(&suffix, b"PK\x01\x02")[0];
    let ending = positions(&suffix, b"PK\x05\x06")[0];
    let local_offset = number32(&suffix, central + 42) + prefix.len() as u32;
    let central_offset = number32(&suffix, ending + 16) + prefix.len() as u32;
    set32(&mut suffix, central + 42, local_offset);
    set32(&mut suffix, ending + 16, central_offset);
    [prefix, &suffix].concat()
}

#[test]
fn only_the_preflighted_footer_can_drive_library_metadata_allocations() {
    let prefix = zip_bytes(
        &[("old-one", b"old"), ("old-two", b"old")],
        CompressionMethod::Stored,
    );
    let mut suffix = zip_bytes(&[("current", b"new")], CompressionMethod::Stored);
    let central = positions(&suffix, b"PK\x01\x02")[0];
    let ending = positions(&suffix, b"PK\x05\x06")[0];
    let name_length = u16::from_le_bytes(suffix[central + 28..central + 30].try_into().unwrap());
    let directory_size = number32(&suffix, ending + 12);
    set16(&mut suffix, central + 30, 4);
    suffix.splice(
        central + 46 + name_length as usize..central + 46 + name_length as usize,
        [1, 0x99, 0, 0],
    );
    set32(&mut suffix, ending + 4 + 12, directory_size + 4);
    let malicious = appended_archive(&prefix, suffix);
    assert_eq!(
        ZipArchive::with_config(
            zip::read::Config {
                archive_offset: zip::read::ArchiveOffset::Known(0),
            },
            Cursor::new(&malicious),
        )
        .unwrap()
        .len(),
        2
    );
    let directory = tempfile::tempdir().unwrap();
    assert!(
        extract(
            &malicious,
            directory.path(),
            ArchiveLimits {
                maximum_entries: 1,
                ..ArchiveLimits::course()
            },
        )
        .is_err()
    );
    assert!(!directory.path().join("extracted").exists());

    let mut with_comment = appended_archive(
        &prefix,
        zip_bytes(&[("current", b"new")], CompressionMethod::Stored),
    );
    let ending = *positions(&with_comment, b"PK\x05\x06").last().unwrap();
    let old_ending = positions(&prefix, b"PK\x05\x06")[0];
    let mut comment = vec![0; 5000];
    comment.extend_from_slice(&prefix[old_ending..]);
    comment.extend_from_slice(b"end");
    set16(&mut with_comment, ending + 20, comment.len() as u16);
    with_comment.extend(comment);
    assert_eq!(
        ZipArchive::with_config(
            zip::read::Config {
                archive_offset: zip::read::ArchiveOffset::Known(0),
            },
            Cursor::new(&with_comment),
        )
        .unwrap()
        .len(),
        2
    );
    let directory = tempfile::tempdir().unwrap();
    let summary = extract(
        &with_comment,
        directory.path(),
        ArchiveLimits {
            maximum_entries: 1,
            ..ArchiveLimits::course()
        },
    )
    .unwrap();
    assert_eq!(summary.files.len(), 1);
    assert_eq!(summary.files[0].relative_path, "current");
    assert_eq!(
        std::fs::read(directory.path().join("extracted/current")).unwrap(),
        b"new"
    );
    assert!(!directory.path().join("extracted/old-one").exists());
}

fn zip64_end(mut bytes: Vec<u8>) -> Vec<u8> {
    let ending = positions(&bytes, b"PK\x05\x06")[0];
    let mut legacy = bytes[ending..].to_vec();
    let count = u16::from_le_bytes(legacy[10..12].try_into().unwrap()) as u64;
    let size = number32(&legacy, 12) as u64;
    let start = number32(&legacy, 16) as u64;
    let mut extended = [0; 56];
    extended[..4].copy_from_slice(b"PK\x06\x06");
    set64(&mut extended, 4, 44);
    set16(&mut extended, 12, 45);
    set16(&mut extended, 14, 45);
    set64(&mut extended, 24, count);
    set64(&mut extended, 32, count);
    set64(&mut extended, 40, size);
    set64(&mut extended, 48, start);
    let mut locator = [0; 20];
    locator[..4].copy_from_slice(b"PK\x06\x07");
    set64(&mut locator, 8, ending as u64);
    set32(&mut locator, 16, 1);
    set16(&mut legacy, 8, u16::MAX);
    set16(&mut legacy, 10, u16::MAX);
    set32(&mut legacy, 12, u32::MAX);
    set32(&mut legacy, 16, u32::MAX);
    bytes.truncate(ending);
    bytes.extend(extended);
    bytes.extend(locator);
    bytes.extend(legacy);
    bytes
}

#[test]
fn valid_zip64_is_supported_and_corrupt_zip64_boundaries_are_rejected() {
    let base = zip64_end(zip_bytes(
        &[("file", b"valid")],
        CompressionMethod::Deflated,
    ));
    let directory = tempfile::tempdir().unwrap();
    assert_eq!(
        extract(&base, directory.path(), ArchiveLimits::course())
            .unwrap()
            .expanded_bytes,
        5
    );
    let locator = positions(&base, b"PK\x06\x07")[0];
    let extended = positions(&base, b"PK\x06\x06")[0];
    let mut large_record = base.clone();
    large_record.splice(locator..locator, [0; 256]);
    set64(&mut large_record, extended + 4, 44 + 256);
    let limited = tempfile::tempdir().unwrap();
    assert!(matches!(
        extract(
            &large_record,
            limited.path(),
            ArchiveLimits {
                maximum_directory_bytes: 64,
                ..ArchiveLimits::course()
            }
        ),
        Err(ArchiveError::MetadataLimit("ZIP64结束记录字节数"))
    ));
    let mut multidisk = base.clone();
    set32(&mut multidisk, locator + 16, 2);
    let mut out_of_bounds = base.clone();
    set64(&mut out_of_bounds, locator + 8, u64::MAX);
    for bytes in [multidisk, out_of_bounds] {
        let directory = tempfile::tempdir().unwrap();
        assert!(extract(&bytes, directory.path(), ArchiveLimits::course()).is_err());
        assert!(!directory.path().join("extracted").exists());
    }
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file(
            "force-large",
            SimpleFileOptions::default()
                .large_file(true)
                .compression_method(CompressionMethod::Deflated),
        )
        .unwrap();
    writer.write_all(b"small ZIP64 local data").unwrap();
    let directory = tempfile::tempdir().unwrap();
    assert_eq!(
        extract(
            &writer.finish().unwrap().into_inner(),
            directory.path(),
            ArchiveLimits::course()
        )
        .unwrap()
        .expanded_bytes,
        22
    );
}

#[test]
fn corruption_or_cancellation_removes_only_the_new_staging_directory() {
    let directory = tempfile::tempdir().unwrap();
    let outside = directory.path().join("outside.txt");
    std::fs::write(&outside, b"untouched").unwrap();
    let mut bytes = zip_bytes(
        &[("first.txt", b"complete"), ("second.txt", b"must fail")],
        CompressionMethod::Stored,
    );
    let central = positions(&bytes, b"PK\x01\x02")[1];
    let local = positions(&bytes, b"PK\x03\x04")[1];
    set32(&mut bytes, central + 16, 0);
    set32(&mut bytes, local + 14, 0);
    assert!(extract(&bytes, directory.path(), ArchiveLimits::course()).is_err());
    assert!(!directory.path().join("extracted").exists());
    assert_eq!(std::fs::read(&outside).unwrap(), b"untouched");
    let input_path = directory.path().join("input.zip");
    std::fs::write(
        &input_path,
        zip_bytes(
            &[("first.txt", &vec![b'a'; 200 * 1024])],
            CompressionMethod::Deflated,
        ),
    )
    .unwrap();
    let mut input = AbsoluteFile::open(&input_path).unwrap();
    let destination = directory.path().join("cancelled");
    assert!(matches!(
        extract_to_new_directory(&mut input, &destination, ArchiveLimits::course(), || {
            std::fs::metadata(destination.join("first.txt"))
                .is_ok_and(|metadata| metadata.len() > 0)
        }),
        Err(ArchiveError::Cancelled)
    ));
    assert!(!destination.exists());
    assert_eq!(std::fs::read(&outside).unwrap(), b"untouched");
    assert!(matches!(
        extract_to_new_directory(&mut input, &destination, ArchiveLimits::course(), || true),
        Err(ArchiveError::Cancelled)
    ));
    assert!(!destination.exists());
}

#[test]
fn existing_destinations_are_preserved_and_input_is_read_only() {
    let directory = tempfile::tempdir().unwrap();
    let input_path = directory.path().join("input.zip");
    let bytes = zip_bytes(&[("file", b"good")], CompressionMethod::Stored);
    std::fs::write(&input_path, &bytes).unwrap();
    let destination = directory.path().join("existing");
    std::fs::create_dir(&destination).unwrap();
    let marker = destination.join("keep.txt");
    std::fs::write(&marker, b"keep").unwrap();
    let mut input = AbsoluteFile::open(&input_path).unwrap();
    assert!(matches!(
        extract_to_new_directory(&mut input, &destination, ArchiveLimits::course(), || false),
        Err(ArchiveError::DestinationExists(_))
    ));
    assert_eq!(std::fs::read(&marker).unwrap(), b"keep");
    assert_eq!(std::fs::read(input.path()).unwrap(), bytes);
    assert!(AbsoluteFile::open("relative.zip").is_err());
    #[cfg(windows)]
    {
        assert!(
            std::fs::OpenOptions::new()
                .write(true)
                .open(&input_path)
                .is_err()
        );
        assert!(std::fs::rename(&input_path, directory.path().join("replacement.zip")).is_err());
    }
}

#[cfg(windows)]
#[test]
fn input_paths_never_follow_a_windows_junction() {
    use std::os::windows::process::CommandExt;
    let directory = tempfile::tempdir().unwrap();
    let outside = directory.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    let bytes = zip_bytes(&[("file", b"unchanged")], CompressionMethod::Stored);
    let input = outside.join("input.zip");
    std::fs::write(&input, &bytes).unwrap();
    let link = directory.path().join("linked input");
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", "New-Item -ItemType Junction -Path $env:MATH_BANK_TEST_LINK -Target $env:MATH_BANK_TEST_TARGET -ErrorAction Stop | Out-Null"])
        .env("MATH_BANK_TEST_LINK", &link)
        .env("MATH_BANK_TEST_TARGET", &outside)
        .creation_flags(0x08000000)
        .output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(matches!(
        AbsoluteFile::open(link.join("input.zip")),
        Err(ArchiveError::UnsafeFilesystemPath(_))
    ));
    std::fs::remove_dir(link).unwrap();
    assert_eq!(std::fs::read(input).unwrap(), bytes);
}
