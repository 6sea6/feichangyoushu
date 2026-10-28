use lopdf::{Document, Stream, dictionary};
use math_bank_render::PdfiumWorker;
use sha2::{Digest, Sha256};
use std::path::PathBuf;

fn pdf_bytes() -> Vec<u8> {
    let mut document = Document::with_version("1.7");
    let pages_id = document.new_object_id();
    let content_id = document.add_object(Stream::new(dictionary! {}, b"q Q".to_vec()));
    let page_id = document.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages_id, "Contents" => content_id,
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        "Resources" => dictionary! {},
    });
    document.objects.insert(
        pages_id,
        dictionary! {
            "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1,
        }
        .into(),
    );
    let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    document.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    bytes
}

#[test]
fn relative_or_unpinned_pdfium_is_rejected_before_loading() {
    assert!(PdfiumWorker::from_directory(std::path::Path::new("resources/pdfium")).is_err());
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("pdfium.dll"), b"not a library").unwrap();
    assert!(PdfiumWorker::from_directory(directory.path()).is_err());
}

#[test]
#[ignore = "requires MATH_BANK_PDFIUM_DIRECTORY containing the pinned Windows x64 DLL"]
fn pinned_native_worker_checks_bytes_serially_and_survives_invalid_input() {
    let directory = PathBuf::from(std::env::var_os("MATH_BANK_PDFIUM_DIRECTORY").unwrap());
    let worker = PdfiumWorker::from_directory(&directory).unwrap();
    let same = PdfiumWorker::from_directory(&directory).unwrap();
    assert!(worker.validate(b"not pdf".to_vec()).is_err());
    assert!(worker.validate(b"%PDF-corrupt".to_vec()).is_err());
    let bytes = pdf_bytes();
    let mut encrypted = Document::load_mem(&bytes).unwrap();
    encrypted.trailer.set(
        "ID",
        vec![
            lopdf::Object::string_literal(b"synthetic file id".to_vec()),
            lopdf::Object::string_literal(b"synthetic file id".to_vec()),
        ],
    );
    let state = lopdf::EncryptionState::try_from(lopdf::EncryptionVersion::V2 {
        document: &encrypted,
        owner_password: "owner",
        user_password: "secret",
        key_length: 128,
        permissions: lopdf::Permissions::all(),
    })
    .unwrap();
    encrypted.encrypt(&state).unwrap();
    let mut encrypted_bytes = Vec::new();
    encrypted.save_to(&mut encrypted_bytes).unwrap();
    assert!(worker.validate(encrypted_bytes).is_err());
    let mut zero_pages = Document::load_mem(&bytes).unwrap();
    let pages_id = zero_pages.get_pages().values().next().copied().unwrap();
    let parent = zero_pages
        .get_dictionary(pages_id)
        .unwrap()
        .get(b"Parent")
        .unwrap()
        .as_reference()
        .unwrap();
    let pages = zero_pages
        .get_object_mut(parent)
        .unwrap()
        .as_dict_mut()
        .unwrap();
    pages.set("Kids", Vec::<lopdf::Object>::new());
    pages.set("Count", 0);
    let mut empty_bytes = Vec::new();
    zero_pages.save_to(&mut empty_bytes).unwrap();
    assert!(worker.validate(empty_bytes).is_err());
    let expected = hex::encode(Sha256::digest(&bytes));
    let mut threads = Vec::new();
    for _ in 0..4 {
        let worker = same.clone();
        let bytes = bytes.clone();
        threads.push(std::thread::spawn(move || worker.validate(bytes).unwrap()));
    }
    for thread in threads {
        let result = thread.join().unwrap();
        assert_eq!(result.pages, 1);
        assert_eq!(result.sha256, expected);
        assert_eq!(result.size, bytes.len());
    }
    let other = tempfile::tempdir().unwrap();
    std::fs::copy(
        directory.join("pdfium.dll"),
        other.path().join("pdfium.dll"),
    )
    .unwrap();
    assert!(PdfiumWorker::from_directory(other.path()).is_err());
    assert_eq!(worker.validate(bytes).unwrap().pages, 1);
}
