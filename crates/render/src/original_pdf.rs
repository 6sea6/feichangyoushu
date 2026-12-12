use crate::{RenderError, Result};
use pdfium_render::prelude::Pdfium;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Mutex, mpsc},
};

pub const PDFIUM_DLL_SHA256: &str =
    "79d4676b656cfb1abcea88f9ade3b4b0826c5200382db5f4ec72a636c598c118";

static WORKER: Mutex<Option<(PathBuf, PdfiumWorker)>> = Mutex::new(None);

#[derive(Debug, Serialize)]
pub struct ValidatedOriginalPdf {
    pub sha256: String,
    pub size: usize,
    pub pages: i32,
}

struct Request {
    input: PdfInput,
    reply: mpsc::SyncSender<Result<ValidatedOriginalPdf>>,
}

enum PdfInput {
    Bytes(Vec<u8>),
    File(File),
}

#[derive(Clone)]
pub struct PdfiumWorker {
    sender: mpsc::SyncSender<Request>,
}

fn failure(error: impl std::fmt::Display) -> RenderError {
    RenderError::Pdfium(error.to_string())
}

fn verified_library(directory: &Path) -> Result<(PathBuf, File)> {
    if !directory.is_absolute() {
        return Err(failure("PDFium资源目录必须为绝对路径"));
    }
    let directory = directory.canonicalize()?;
    let path = directory.join("pdfium.dll");
    let metadata = std::fs::symlink_metadata(&path)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(failure("PDFium必须为资源目录中的常规文件"));
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1);
    }
    let mut file = options.open(&path)?;
    let mut digest = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    if hex::encode(digest.finalize()) != PDFIUM_DLL_SHA256 {
        return Err(failure("PDFium DLL的SHA256与锁定版本不符"));
    }
    Ok((path, file))
}

fn validate(pdfium: &Pdfium, bytes: &[u8]) -> Result<ValidatedOriginalPdf> {
    if !bytes.starts_with(b"%PDF-") {
        return Err(failure("原稿不是PDF文件"));
    }
    let document = pdfium
        .load_pdf_from_byte_slice(bytes, None)
        .map_err(failure)?;
    let pages = document.pages().len();
    if pages < 1 {
        return Err(failure("原PDF须可读取且至少包含一页"));
    }
    Ok(ValidatedOriginalPdf {
        sha256: hex::encode(Sha256::digest(bytes)),
        size: bytes.len(),
        pages,
    })
}

fn validate_file(pdfium: &Pdfium, mut file: File) -> Result<ValidatedOriginalPdf> {
    file.seek(SeekFrom::Start(0))?;
    let mut header = [0; 5];
    file.read_exact(&mut header)?;
    if &header != b"%PDF-" {
        return Err(failure("原稿不是PDF文件"));
    }
    file.seek(SeekFrom::Start(0))?;
    let mut digest = Sha256::new();
    let mut size = 0_usize;
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
        size += count;
    }
    file.seek(SeekFrom::Start(0))?;
    let document = pdfium.load_pdf_from_reader(file, None).map_err(failure)?;
    let pages = document.pages().len();
    if pages < 1 {
        return Err(failure("原PDF须可读取且至少包含一页"));
    }
    Ok(ValidatedOriginalPdf {
        sha256: hex::encode(digest.finalize()),
        size,
        pages,
    })
}

fn receive_validation(response:mpsc::Receiver<Result<ValidatedOriginalPdf>>,timeout:std::time::Duration)->Result<ValidatedOriginalPdf>{
    response.recv_timeout(timeout).map_err(failure)?
}

#[test]
fn stalled_worker_times_out(){
    let (_sender,response)=mpsc::sync_channel(1);
    assert!(receive_validation(response,std::time::Duration::from_millis(10)).is_err());
}

impl PdfiumWorker {
    pub fn from_directory(directory: &Path) -> Result<Self> {
        let mut global = WORKER.lock().map_err(failure)?;
        if let Some((loaded_path, worker)) = global.as_ref() {
            if !directory.is_absolute() || *loaded_path != directory.canonicalize()?.join("pdfium.dll") {
                return Err(failure("进程已绑定另一个PDFium资源目录"));
            }
            // The worker retains the verified non-writable/non-deletable DLL handle.
            return Ok(worker.clone());
        }
        let (path, library_file) = verified_library(directory)?;
        let (sender, receiver) = mpsc::sync_channel::<Request>(2);
        let (ready_sender, ready_receiver) = mpsc::sync_channel(1);
        let load_path = path.clone();
        std::thread::Builder::new()
            .name("original-pdf-validation".into())
            .spawn(move || {
                let _library_file = library_file;
                let pdfium = match Pdfium::bind_to_library(&load_path) {
                    Ok(bindings) => Pdfium::new(bindings),
                    Err(error) => {
                        let _ = ready_sender.send(Err(error.to_string()));
                        return;
                    }
                };
                if ready_sender.send(Ok(())).is_err() {
                    return;
                }
                while let Ok(request) = receiver.recv() {
                    let result = match request.input {
                        PdfInput::Bytes(bytes) => validate(&pdfium, &bytes),
                        PdfInput::File(file) => validate_file(&pdfium, file),
                    };
                    let _ = request.reply.send(result);
                }
            })?;
        ready_receiver.recv_timeout(std::time::Duration::from_secs(60)).map_err(failure)?.map_err(failure)?;
        let worker = Self { sender };
        *global = Some((path, worker.clone()));
        Ok(worker)
    }

    fn enqueue(&self,mut request:Request)->Result<()>{
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(60);
        loop {
            match self.sender.try_send(request){
                Ok(())=>return Ok(()),
                Err(mpsc::TrySendError::Full(pending)) if std::time::Instant::now()<deadline=>{
                    request=pending;
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(error)=>return Err(failure(error)),
            }
        }
    }
    pub fn validate(&self, bytes: Vec<u8>) -> Result<ValidatedOriginalPdf> {
        let (reply, response) = mpsc::sync_channel(1);
        self.enqueue(Request {input:PdfInput::Bytes(bytes),reply})?;
        receive_validation(response,std::time::Duration::from_secs(60))
    }

    pub fn validate_file(&self, file: File) -> Result<ValidatedOriginalPdf> {
        let (reply, response) = mpsc::sync_channel(1);
        self.enqueue(Request {input:PdfInput::File(file),reply})?;
        receive_validation(response,std::time::Duration::from_secs(60))
    }
}
