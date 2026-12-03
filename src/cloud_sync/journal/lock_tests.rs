// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
//! Exercise lock ownership in a subprocess so a paused fork cannot hold other tests' locks.

use super::*;
use std::ffi::c_void;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;

unsafe extern "C" {
    fn fork() -> i32;
    fn close(fd: i32) -> i32;
    fn read(fd: i32, buffer: *mut c_void, count: usize) -> isize;
    fn write(fd: i32, buffer: *const c_void, count: usize) -> isize;
    fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
    fn _exit(status: i32) -> !;
}

fn reap(pid: i32) -> std::io::Result<()> {
    let mut status = 0;
    loop {
        let result = unsafe { waitpid(pid, &mut status, 0) };
        if result == pid {
            return if status == 0 { Ok(()) } else { Err(std::io::Error::other(format!("Lock helper exited with {status}"))) };
        }
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted { return Err(error); }
    }
}

struct InheritedDescriptor { pid: i32, release: Option<UnixStream> }

impl InheritedDescriptor {
    fn start() -> std::io::Result<Self> {
        let (mut ready_read, ready_write) = UnixStream::pair()?;
        let (release_read, release_write) = UnixStream::pair()?;
        let ready_read_fd = ready_read.as_raw_fd();
        let ready_write_fd = ready_write.as_raw_fd();
        let release_read_fd = release_read.as_raw_fd();
        let release_write_fd = release_write.as_raw_fd();
        let pid = unsafe { fork() };
        if pid < 0 { return Err(std::io::Error::last_os_error()); }
        if pid == 0 {
            // Only async-signal-safe calls are allowed between fork and _exit.
            unsafe {
                close(ready_read_fd);
                close(release_write_fd);
                let ready = [1u8];
                if write(ready_write_fd, ready.as_ptr().cast(), 1) != 1 { _exit(1); }
                let mut release = [0u8];
                let result = read(release_read_fd, release.as_mut_ptr().cast(), 1);
                _exit(if result >= 0 { 0 } else { 1 });
            }
        }
        drop(ready_write);
        drop(release_read);
        let child = Self { pid, release: Some(release_write) };
        ready_read.read_exact(&mut [0u8])?;
        Ok(child)
    }

    fn finish(mut self) -> std::io::Result<()> {
        self.release.take();
        reap(std::mem::replace(&mut self.pid, 0))
    }
}

impl Drop for InheritedDescriptor {
    fn drop(&mut self) {
        self.release.take();
        if self.pid > 0 { let _ = reap(self.pid); }
    }
}

#[test]
fn owned_journal_releases_lock_while_preexec_child_holds_descriptor() -> Result<()> {
    const CHILD: &str = "FEI_JOURNAL_OWNER_LOCK_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "cloud_sync::journal::lock_tests::owned_journal_releases_lock_while_preexec_child_holds_descriptor", "--nocapture"])
            .env(CHILD, "1").output()?;
        ensure!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return Ok(());
    }
    let fixture = HistoryFixture::new()?;
    let journal = Journal::open(&fixture.0, None)?;
    ensure!(Journal::open(&fixture.0, None).is_err(), "A live owner must exclude another journal");
    let child = InheritedDescriptor::start()?;
    drop(journal);
    let reopened = Journal::open(&fixture.0, None).context("The owner was dropped while its descriptor remains in a pre-exec child")?;
    drop(reopened);
    child.finish()?;
    Ok(())
}

#[test]
fn borrowed_journal_does_not_unlock_the_outer_owner() -> Result<()> {
    let fixture = HistoryFixture::new()?;
    let lock = OpenOptions::new().write(true).create(true).truncate(false).open(fixture.0.join("sync.lock"))?;
    lock.try_lock()?;
    let journal = Journal::open_borrowed(&fixture.0, None, &lock)?;
    drop(journal);
    ensure!(Journal::open(&fixture.0, None).is_err(), "Dropping a borrowed journal must not release the outer owner");
    lock.unlock()?;
    drop(lock);
    drop(Journal::open(&fixture.0, None)?);
    Ok(())
}
