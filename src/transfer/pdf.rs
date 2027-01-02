//! Stage on the destination volume. Never remove a user's last good export.
use std::{fs, io::{self, Read, Seek, SeekFrom}, path::{Path, PathBuf}};
use std::os::unix::fs::{MetadataExt, DirBuilderExt};

#[derive(PartialEq)]
struct Version(u64, u64, u64, i64, i64, i64, i64);

fn version(path: &Path) -> io::Result<Option<Version>> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => Ok(Some(Version(m.dev(), m.ino(), m.len(), m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec()))),
        Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub(super) struct Export {
    pub stage: PathBuf,
    target: PathBuf,
    previous: Option<Version>,
}

impl Export {
    pub fn new(target: PathBuf, panel_confirmed: bool) -> io::Result<Self> {
        let previous = version(&target)?;
        if !panel_confirmed && previous.is_some() { return Err(io::ErrorKind::AlreadyExists.into()); }
        let dir = target.with_file_name(format!(".fei-{}", uuid::Uuid::new_v4()));
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        Ok(Self { stage: dir.join("export.pdf"), target, previous })
    }

    pub fn finish(self, rendered: bool) -> io::Result<()> {
        if !rendered || version(&self.stage)?.is_none() { return Err(io::ErrorKind::InvalidData.into()); }
        let mut file = fs::File::open(&self.stage)?;
        let mut header = [0; 5];
        file.read_exact(&mut header)?;
        let mut tail = [0; 1024];
        let n = file.seek(SeekFrom::End(0))?.min(tail.len() as u64) as usize;
        file.seek(SeekFrom::End(-(n as i64)))?;
        file.read_exact(&mut tail[..n])?;
        if &header != b"%PDF-" || !tail[..n].trim_ascii_end().ends_with(b"%%EOF") || !readable(&self.stage) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        file.sync_all()?;
        if self.previous.is_none() {
            // Publish atomically without overwriting even if another export just won.
            return publish_new(&self.stage, &self.target);
        }
        if version(&self.target)? != self.previous { return Err(io::ErrorKind::AlreadyExists.into()); }
        fs::rename(&self.stage, &self.target)
    }
}

impl Drop for Export {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.stage);
        if let Some(dir) = self.stage.parent() { let _ = fs::remove_dir(dir); }
    }
}

fn publish_new(stage: &Path, target: &Path) -> io::Result<()> {
    use std::{ffi::{CString, c_char}, os::unix::ffi::OsStrExt};
    unsafe extern "C" { fn renamex_np(from: *const c_char, to: *const c_char, flags: u32) -> i32; }
    let from = CString::new(stage.as_os_str().as_bytes())?;
    let to = CString::new(target.as_os_str().as_bytes())?;
    // Both strings remain live until renamex_np returns.
    if unsafe { renamex_np(from.as_ptr(), to.as_ptr(), 4) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

// WebKit writes a local, unencrypted PDF. Check the page tree as well as the trailer.
fn readable(path: &Path) -> bool {
    use std::{ffi::c_void, os::unix::ffi::OsStrExt};
    type Ref = *const c_void;
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(allocator: Ref, bytes: *const u8, size: isize, directory: u8) -> Ref;
        fn CFRelease(value: Ref);
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGPDFDocumentCreateWithURL(url: Ref) -> Ref;
        fn CGPDFDocumentGetNumberOfPages(doc: Ref) -> usize;
        fn CGPDFDocumentGetPage(doc: Ref, index: usize) -> Ref;
        fn CGPDFDocumentRelease(doc: Ref);
    }
    let bytes = path.as_os_str().as_bytes();
    // Each Create owns one reference. Pages are borrowed from the live document.
    unsafe {
        let url = CFURLCreateFromFileSystemRepresentation(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize, 0);
        if url.is_null() { return false; }
        let doc = CGPDFDocumentCreateWithURL(url);
        CFRelease(url);
        if doc.is_null() { return false; }
        let n = CGPDFDocumentGetNumberOfPages(doc);
        let valid = n > 0 && (1..=n).all(|i| !CGPDFDocumentGetPage(doc, i).is_null());
        CGPDFDocumentRelease(doc);
        valid
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn two_pages() -> Vec<u8> {
        use std::fmt::Write;
        let mut s = String::from("%PDF-1.4\n");
        let mut x = String::from("xref\n0 5\n0000000000 65535 f \n");
        for (i, body) in ["Catalog /Pages 2 0 R", "Pages /Kids [3 0 R 4 0 R] /Count 2",
            "Page /Parent 2 0 R /MediaBox [0 0 100 100]", "Page /Parent 2 0 R /MediaBox [0 0 100 100]"].iter().enumerate() {
            writeln!(x, "{:010} 00000 n ", s.len()).unwrap();
            writeln!(s, "{} 0 obj\n<< /Type /{} >>\nendobj", i + 1, body).unwrap();
        }
        format!("{s}{x}trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n", s.len()).into_bytes()
    }

    #[test]
    fn protect_existing_and_concurrent_pdf_exports() {
        let path = std::env::temp_dir().join(format!("飞记-{}.pdf", uuid::Uuid::new_v4()));
        let good = two_pages();
        let stage = |data: &[u8]| {
            let e = Export::new(path.clone(), true).unwrap();
            fs::write(&e.stage, data).unwrap();
            e
        };
        let first = stage(&good);
        let other = stage(&good);
        first.finish(true).unwrap();
        assert!(other.finish(true).is_err());
        fs::write(&path, b"old").unwrap();
        assert!(Export::new(path.clone(), false).is_err());
        for (ok, data) in [(false, &good[..]), (true, &good[..good.len()-7]), (true, b"%PDF-1.4\n%%EOF" as &[u8])] {
            let e = stage(data);
            let tmp = e.stage.clone();
            assert!(e.finish(ok).is_err());
            assert!(!tmp.exists());
            assert_eq!(fs::read(&path).unwrap(), b"old");
        }
        let change = stage(&good);
        fs::write(&path, b"later").unwrap();
        assert!(change.finish(true).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"later");
        stage(&good).finish(true).unwrap();
        assert_eq!(fs::read(&path).unwrap(), good);
        fs::remove_file(path).unwrap();
    }
}
