//! A file's Authenticode signature as Get-AuthenticodeSignature reports it: its status (Valid, NotSigned,
//! HashMismatch ...) and its signer's subject (`CN=Microsoft Corporation, O=Microsoft Corporation, ...`).
//! Windows' own check (WinVerifyTrust), with no revocation lookup, so nothing goes online.

use std::path::Path;
use std::ptr::null_mut;

use windows_sys::Win32::Security::Cryptography::{
    CERT_NAME_STR_REVERSE_FLAG, CERT_X500_NAME_STR, CertNameToStrW, X509_ASN_ENCODING,
};
use windows_sys::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOCATION_CHECK_NONE, WTD_REVOKE_NONE,
    WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvCertFromChain,
    WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
};

/// What the check found.
#[derive(Debug, Clone)]
pub(crate) struct Signature {
    /// Get-AuthenticodeSignature's Status: Valid, NotSigned, HashMismatch, NotTrusted, NotSupportedFileFormat,
    /// Incompatible or UnknownError.
    pub(crate) status: &'static str,
    /// The signer's certificate subject, most significant part last (.NET's X509Certificate.Subject).
    pub(crate) subject: Option<String>,
}

impl Signature {
    /// Valid and signed by Microsoft Corporation (the script: Status Valid and a subject like
    /// 'CN=Microsoft Corporation,*').
    pub(crate) fn is_microsoft(&self) -> bool {
        self.status == "Valid"
            && self.subject.as_deref().is_some_and(|s| {
                s.len() >= 25
                    && s.as_bytes()[..25].eq_ignore_ascii_case(b"CN=Microsoft Corporation,")
            })
    }
}

/// Get-AuthenticodeSignature's status for WinVerifyTrust's result (PowerShell's own mapping).
fn status_of(code: i32) -> &'static str {
    match code as u32 {
        0 => "Valid",
        0x8009_0008 => "Incompatible",               // NTE_BAD_ALGID
        0x800b_0100 => "NotSigned",                  // TRUST_E_NOSIGNATURE
        0x8009_6010 | 0x8009_200d => "HashMismatch", // TRUST_E_BAD_DIGEST, CRYPT_E_BAD_MSG
        0x800b_0001 => "NotSupportedFileFormat",     // TRUST_E_PROVIDER_UNKNOWN
        0x800b_0111 => "NotTrusted",                 // TRUST_E_EXPLICIT_DISTRUST
        _ => "UnknownError",
    }
}

/// Checks the signature embedded in the file at `path`.
pub(crate) fn check(path: &Path) -> Signature {
    let file = crate::system::wide(path);
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: file.as_ptr(),
        hFile: null_mut(),
        pgKnownSubject: null_mut(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: filled structures that live through this call and the closing one below.
    let code = unsafe { WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast()) };
    let subject = signer_subject(&data);
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: as above; closes the state the first call opened.
    unsafe { WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast()) };
    Signature {
        status: status_of(code),
        subject,
    }
}

/// The first signer's certificate subject from the state a verifying WinVerifyTrust left open.
fn signer_subject(data: &WINTRUST_DATA) -> Option<String> {
    if data.hWVTStateData.is_null() {
        return None;
    }
    // SAFETY: the state WinVerifyTrust opened, still open; each pointer is checked before it is followed, and
    // they all stay valid until the state is closed.
    unsafe {
        let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
        if provider.is_null() {
            return None;
        }
        let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
        if signer.is_null() {
            return None;
        }
        let cert = WTHelperGetProvCertFromChain(signer, 0);
        if cert.is_null() || (*cert).pCert.is_null() || (*(*cert).pCert).pCertInfo.is_null() {
            return None;
        }
        let name = &raw const (*(*(*cert).pCert).pCertInfo).Subject;
        let kind = CERT_X500_NAME_STR | CERT_NAME_STR_REVERSE_FLAG;
        let len = CertNameToStrW(X509_ASN_ENCODING, name, kind, null_mut(), 0);
        if len <= 1 {
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        CertNameToStrW(X509_ASN_ENCODING, name, kind, buf.as_mut_ptr(), len);
        Some(String::from_utf16_lossy(&buf[..len as usize - 1]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unsigned_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plain.dll");
        std::fs::write(&path, b"MZ not really a program").unwrap();
        let signature = check(&path);
        assert_ne!(signature.status, "Valid");
        assert!(!signature.is_microsoft());
    }

    #[test]
    fn microsoft_signed_files() {
        // Programs that carry Microsoft's signature in the file itself: the Agility SDK's DLL where an earlier
        // get-d3d12 put it (read only), and the Visual Studio installer's vswhere.
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(3)
            .unwrap()
            .to_path_buf();
        let program_files = std::env::var_os("ProgramFiles(x86)").map(std::path::PathBuf::from);
        let candidates = [
            Some(repo.join(r"d3d12\target\diag\D3D12\D3D12Core.dll")),
            program_files.map(|p| p.join(r"Microsoft Visual Studio\Installer\vswhere.exe")),
        ];
        let mut checked = 0;
        for path in candidates.into_iter().flatten().filter(|p| p.is_file()) {
            let signature = check(&path);
            assert!(
                signature.is_microsoft(),
                "{}: {signature:?}",
                path.display()
            );
            checked += 1;
        }
        if checked == 0 {
            eprintln!("no Microsoft-signed file found here: skipped");
        }
    }

    #[test]
    fn subject_rule() {
        let s = |status, subject: &str| Signature {
            status,
            subject: Some(subject.into()),
        };
        assert!(
            s(
                "Valid",
                "CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US"
            )
            .is_microsoft()
        );
        assert!(s("Valid", "cn=microsoft corporation, O=x").is_microsoft());
        assert!(!s("Valid", "CN=Microsoft Corporation Fake, O=x").is_microsoft());
        assert!(!s("Valid", "CN=Someone Else, O=Microsoft Corporation").is_microsoft());
        assert!(!s("HashMismatch", "CN=Microsoft Corporation, O=x").is_microsoft());
    }
}
