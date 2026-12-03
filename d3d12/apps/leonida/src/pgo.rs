//! BobsVI: the instrumented build that teaches the turbo build (feature `pgo-dump`, built by
//! `scripts\build-nvidia.ps1 -Profile pgo` with `-Cprofile-generate`).
//!
//! LLVM's profiler writes its counters at a clean exit only. A lost card ends the process
//! through the runtime's own failure path, and the title may end it too, so that write can be
//! skipped and the run's profile lost. Here a thread writes the counters every 30 s. The scripts
//! put `%m` in `LLVM_PROFILE_FILE`, which makes each write merge into the file already there;
//! the counters are then set back to zero, so the next write adds only what ran since (and the
//! write at a clean exit, the rest).

#[cfg(feature = "pgo-dump")]
unsafe extern "C" {
    /// LLVM's profiler runtime, linked into every `-Cprofile-generate` build: 0 when written.
    fn __llvm_profile_write_file() -> i32;
    fn __llvm_profile_reset_counters();
}

/// Starts the thread that writes the profile (the `pgo-dump` build only).
#[cfg(feature = "pgo-dump")]
pub(crate) fn start() {
    const EVERY: std::time::Duration = std::time::Duration::from_secs(30);
    let started = std::thread::Builder::new().name("leonida-pgo-dump".into()).spawn(|| {
        let mut written = 0u64;
        loop {
            std::thread::sleep(EVERY);
            // SAFETY: the profiler runtime is linked in this build (`-Cprofile-generate`); both
            // calls take no arguments, and counters other threads bump meanwhile are only lost
            // (or kept) for one write.
            let failed = unsafe { __llvm_profile_write_file() };
            if failed == 0 {
                // SAFETY: as above.
                unsafe { __llvm_profile_reset_counters() };
                written += 1;
                if written == 1 {
                    eprintln!("PGO: the record of which code runs is written every 30 s (LLVM_PROFILE_FILE)");
                }
            } else {
                eprintln!("PGO: the record could not be written ({failed})");
            }
        }
    });
    if let Err(e) = started {
        eprintln!("PGO: no thread to write the record ({e}); it is written at a clean exit only");
    }
}

/// Nothing outside the `pgo-dump` build.
#[cfg(not(feature = "pgo-dump"))]
pub(crate) fn start() {}
