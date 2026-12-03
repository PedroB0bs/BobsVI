//! What the scripts asked Windows through WMI and .NET, asked through Win32 here: the card's memory and name, the
//! RAM, the Windows build, whether this runs elevated, the local time; and the console and job-object handling the
//! launcher needs. Each `unsafe` block is one call with buffers owned by the caller.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::Path;

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, HWND};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, REG_BINARY, REG_DWORD, REG_QWORD, RRF_RT_ANY,
    RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
};

/// A string as Windows wants it: UTF-16 with a closing zero.
pub fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// A UTF-16 buffer up to its first zero.
pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    OsString::from_wide(&buf[..end]).to_string_lossy().into_owned()
}

/// Whether this process runs elevated (as administrator). NVIDIA's driver keeps an elevated program's shader cache
/// in another folder, which is why the scripts and the launcher warn about it.
pub fn elevated() -> bool {
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: the pseudo handle of this process, and an out pointer to a handle we close below.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return false;
    }
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut size = 0u32;
    // SAFETY: `elevation` is the structure TokenElevation fills, with its size given.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        )
    };
    // SAFETY: the token opened above.
    unsafe { CloseHandle(token) };
    ok != 0 && elevation.TokenIsElevated != 0
}

/// A registry value under HKEY_LOCAL_MACHINE as text (REG_SZ).
fn hklm_string(subkey: &str, value: &str) -> Option<String> {
    let (subkey, value) = (wide(subkey), wide(value));
    let mut buf = vec![0u16; 256];
    let mut bytes = (buf.len() * 2) as u32;
    // SAFETY: the buffer and its size in bytes; the names are zero-terminated.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    (status == ERROR_SUCCESS).then(|| from_wide(&buf))
}

/// Windows' build number (`Win32_OperatingSystem.BuildNumber`): under 22000 is Windows 10.
pub fn windows_build() -> u32 {
    hklm_string(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber")
        .and_then(|b| b.trim().parse().ok())
        .unwrap_or(0)
}

/// The RAM Windows has (`Win32_ComputerSystem.TotalPhysicalMemory`), 0 when unknown.
pub fn total_ram() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: a plain structure of numbers, zero is a valid value for it.
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: the structure with its length set, as the call asks.
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 { 0 } else { status.ullTotalPhys }
}

/// The largest display adapter's own memory, from its driver's key (HardwareInformation.qwMemorySize; WMI's
/// AdapterRAM stops at 4 GB), as play-nvidia.ps1 reads it; 0 when unknown.
pub fn largest_vram() -> u64 {
    let class = wide(r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}");
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: an out pointer to a key closed below.
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, class.as_ptr(), 0, KEY_ENUMERATE_SUB_KEYS | KEY_QUERY_VALUE, &mut key) }
        != ERROR_SUCCESS
    {
        return 0;
    }
    let value = wide("HardwareInformation.qwMemorySize");
    let mut best = 0u64;
    for index in 0.. {
        let mut name = [0u16; 256];
        let mut len = name.len() as u32;
        // SAFETY: the name buffer and its length in characters; the other outputs are not asked for.
        let status = unsafe {
            RegEnumKeyExW(
                key,
                index,
                name.as_mut_ptr(),
                &mut len,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if status != ERROR_SUCCESS {
            break;
        }
        let mut data = [0u8; 16];
        let mut size = data.len() as u32;
        let mut kind = 0u32;
        // SAFETY: the subkey's name (zero-terminated by the call above), and a data buffer with its size. A subkey
        // this user may not read ("Properties") fails here and is passed over.
        let status = unsafe {
            RegGetValueW(key, name.as_ptr(), value.as_ptr(), RRF_RT_ANY, &mut kind, data.as_mut_ptr().cast(), &mut size)
        };
        if status != ERROR_SUCCESS {
            continue;
        }
        let bytes = match kind {
            REG_QWORD | REG_BINARY if size >= 8 => u64::from_le_bytes(data[..8].try_into().unwrap_or([0; 8])),
            REG_DWORD if size >= 4 => u32::from_le_bytes(data[..4].try_into().unwrap_or([0; 4])) as u64,
            _ => 0,
        };
        best = best.max(bytes);
    }
    // SAFETY: the key opened above.
    unsafe { RegCloseKey(key) };
    best
}

/// The names of the display adapters present (`Win32_VideoController.Name`), e.g. "NVIDIA GeForce RTX 3080".
pub fn display_adapter_names() -> Vec<String> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        DIGCF_PRESENT, GUID_DEVCLASS_DISPLAY, SP_DEVINFO_DATA, SPDRP_DEVICEDESC, SPDRP_FRIENDLYNAME,
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDeviceRegistryPropertyW,
    };
    let mut names = Vec::new();
    // SAFETY: the display class's GUID; the set is destroyed below.
    let set = unsafe { SetupDiGetClassDevsW(&GUID_DEVCLASS_DISPLAY, std::ptr::null(), std::ptr::null_mut(), DIGCF_PRESENT) };
    if set == -1 {
        return names;
    }
    for index in 0.. {
        // SAFETY: zero is a valid value of this structure of numbers; its size is set as the call asks.
        let mut info: SP_DEVINFO_DATA = unsafe { std::mem::zeroed() };
        info.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
        // SAFETY: the set from above and the structure just made.
        if unsafe { SetupDiEnumDeviceInfo(set, index, &mut info) } == 0 {
            break;
        }
        for property in [SPDRP_FRIENDLYNAME, SPDRP_DEVICEDESC] {
            let mut buf = [0u16; 256];
            // SAFETY: the buffer and its size in bytes.
            let ok = unsafe {
                SetupDiGetDeviceRegistryPropertyW(
                    set,
                    &info,
                    property,
                    std::ptr::null_mut(),
                    buf.as_mut_ptr().cast(),
                    (buf.len() * 2) as u32,
                    std::ptr::null_mut(),
                )
            };
            if ok != 0 {
                let name = from_wide(&buf);
                if !name.is_empty() {
                    names.push(name);
                    break;
                }
            }
        }
    }
    // SAFETY: the set from SetupDiGetClassDevsW.
    unsafe { SetupDiDestroyDeviceInfoList(set) };
    names
}

/// The local time as (month, day, hour, minute, second), for the scripts' `Get-Date -Format` stamps.
pub fn local_time() -> (u16, u16, u16, u16, u16) {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: a structure of numbers that the call fills.
    let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
    // SAFETY: as above.
    unsafe { GetLocalTime(&mut t) };
    (t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// `Get-Date -Format 'MMdd-HHmmss'`.
pub fn stamp() -> String {
    let (mo, d, h, mi, s) = local_time();
    format!("{mo:02}{d:02}-{h:02}{mi:02}{s:02}")
}

/// `Get-Date -Format HHmmss`.
pub fn clock() -> String {
    let (_, _, h, mi, s) = local_time();
    format!("{h:02}{mi:02}{s:02}")
}

/// A double-click in Explorer gives a console program a console window of its own. The launcher has no use for it:
/// when this process is the only one on its console, the window is hidden and the console let go, so no empty
/// window stays behind. Started from a terminal, the terminal's console is left alone.
pub fn leave_own_console() {
    use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList, GetConsoleWindow};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};
    let mut list = [0u32; 4];
    // SAFETY: the list and its length; the count is what is wanted.
    let count = unsafe { GetConsoleProcessList(list.as_mut_ptr(), list.len() as u32) };
    if count == 1 {
        // SAFETY: plain calls on this process's own console.
        unsafe {
            let window: HWND = GetConsoleWindow();
            if !window.is_null() {
                ShowWindow(window, SW_HIDE);
            }
            FreeConsole();
        }
    }
}

/// Opens a folder (or file) as Explorer would.
pub fn shell_open(path: &Path) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let (verb, file) = (wide("open"), wide(path.as_os_str()));
    // SAFETY: zero-terminated strings; the result is a number, above 32 on success.
    let result = unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL)
    };
    result as isize > 32
}

/// A job object for a process the launcher started, so that Stop ends it and everything it started (the game too),
/// as `taskkill /T /F` did for the Python launcher.
pub struct Job(HANDLE);

// The handle is only a number the kernel resolves: used from the window's thread, made on it too.
unsafe impl Send for Job {}

impl Job {
    pub fn new() -> Option<Self> {
        use windows_sys::Win32::System::JobObjects::CreateJobObjectW;
        // SAFETY: an unnamed job with default security.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        (!handle.is_null()).then_some(Self(handle))
    }

    /// Puts the process in the job; what it starts from then on is in the job too.
    pub fn assign(&self, child: &std::process::Child) -> bool {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
        // SAFETY: both handles are open: the job's own and the child's, which `child` keeps.
        unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle()) != 0 }
    }

    /// Ends every process in the job.
    pub fn terminate(&self) {
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;
        // SAFETY: the job's own handle.
        unsafe { TerminateJobObject(self.0, 1) };
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // Closing the handle ends nothing (the job has no kill-on-close limit): a game left running when the launcher
        // goes keeps running, as it did before.
        // SAFETY: the handle CreateJobObjectW gave, closed once.
        unsafe { CloseHandle(self.0) };
    }
}
