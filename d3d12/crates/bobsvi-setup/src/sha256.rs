//! SHA-256 through Windows' CNG (BCrypt), written as Get-FileHash writes it: 64 upper-case hex digits.

use std::io::Read;
use std::path::Path;
use std::ptr::null_mut;

use anyhow::{Context, Result, bail};
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_ALG_HANDLE, BCRYPT_HASH_HANDLE, BCRYPT_SHA256_ALGORITHM, BCryptCloseAlgorithmProvider,
    BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash, BCryptHashData,
    BCryptOpenAlgorithmProvider,
};

/// A SHA-256 being computed.
pub(crate) struct Sha256 {
    algorithm: BCRYPT_ALG_HANDLE,
    hash: BCRYPT_HASH_HANDLE,
}

impl Sha256 {
    pub(crate) fn new() -> Result<Self> {
        let mut algorithm = null_mut();
        // SAFETY: the algorithm's name is a NUL-terminated constant; the handle is closed in Drop.
        let status = unsafe {
            BCryptOpenAlgorithmProvider(
                &mut algorithm,
                BCRYPT_SHA256_ALGORITHM,
                std::ptr::null(),
                0,
            )
        };
        if status < 0 {
            bail!("Windows could not start SHA-256 ({:#x})", status as u32);
        }
        let mut this = Self {
            algorithm,
            hash: null_mut(),
        };
        // SAFETY: the provider opened above; CNG keeps the hash object itself (no buffer given).
        let status = unsafe {
            BCryptCreateHash(
                this.algorithm,
                &mut this.hash,
                null_mut(),
                0,
                std::ptr::null(),
                0,
                0,
            )
        };
        if status < 0 {
            bail!("Windows could not start SHA-256 ({:#x})", status as u32);
        }
        Ok(this)
    }

    pub(crate) fn update(&mut self, mut data: &[u8]) -> Result<()> {
        while !data.is_empty() {
            let n = data.len().min(u32::MAX as usize);
            // SAFETY: the hash created in new() and `n` readable bytes.
            let status = unsafe { BCryptHashData(self.hash, data.as_ptr(), n as u32, 0) };
            if status < 0 {
                bail!("SHA-256 failed ({:#x})", status as u32);
            }
            data = &data[n..];
        }
        Ok(())
    }

    /// The digest in Get-FileHash's form.
    pub(crate) fn finish(self) -> Result<String> {
        let mut digest = [0u8; 32];
        // SAFETY: the hash created in new() and a 32-byte buffer, SHA-256's length.
        let status =
            unsafe { BCryptFinishHash(self.hash, digest.as_mut_ptr(), digest.len() as u32, 0) };
        if status < 0 {
            bail!("SHA-256 failed ({:#x})", status as u32);
        }
        Ok(digest.iter().map(|b| format!("{b:02X}")).collect())
    }
}

impl Drop for Sha256 {
    fn drop(&mut self) {
        // SAFETY: the handles new() opened, each closed once here.
        unsafe {
            if !self.hash.is_null() {
                BCryptDestroyHash(self.hash);
            }
            BCryptCloseAlgorithmProvider(self.algorithm, 0);
        }
    }
}

/// The SHA-256 of `data`.
#[cfg(test)]
pub(crate) fn of_bytes(data: &[u8]) -> Result<String> {
    let mut hash = Sha256::new()?;
    hash.update(data)?;
    hash.finish()
}

/// The SHA-256 of the file at `path`, as Get-FileHash gives it.
pub(crate) fn of_file(path: &Path) -> Result<String> {
    let mut file =
        std::fs::File::open(path).with_context(|| format!("could not open {}", path.display()))?;
    let mut hash = Sha256::new()?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return hash.finish();
        }
        hash.update(&buf[..n])?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vectors() {
        // FIPS 180-2's examples and the empty message.
        assert_eq!(
            of_bytes(b"").unwrap(),
            "E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855"
        );
        assert_eq!(
            of_bytes(b"abc").unwrap(),
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
        );
        assert_eq!(
            of_bytes(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq").unwrap(),
            "248D6A61D20638B8E5C026930C3E6039A33CE45964FF2167F6ECEDD419DB06C1"
        );
        assert_eq!(
            of_bytes(&vec![b'a'; 1_000_000]).unwrap(),
            "CDC76E5C9914FB9281A1C7E284D73E67F1809A48A497200E046D39CCC7112CD0"
        );
    }

    #[test]
    fn a_file_in_pieces() {
        // Longer than the 1 MB read, so the hash is fed in several pieces.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        std::fs::write(&path, vec![b'a'; 3_000_001]).unwrap();
        let mut whole = Sha256::new().unwrap();
        whole.update(&vec![b'a'; 3_000_001]).unwrap();
        assert_eq!(of_file(&path).unwrap(), whole.finish().unwrap());
    }
}
