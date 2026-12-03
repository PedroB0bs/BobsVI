//! What Windows says about this PC, for `setup`: its build, processor, memory, page file, disks, the programs
//! running, the display adapters, the language and whether this runs as administrator. setup-pc.ps1 read these
//! through WMI and .NET; each is read here from the call or registry value those read in turn.

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_MORE_DATA, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_EXPAND_SZ, REG_MULTI_SZ, RRF_NOEXPAND,
    RRF_RT_ANY, RegGetValueW, RegSetKeyValueW,
};

/// A NUL-terminated UTF-16 copy of `s`, for the Windows calls.
pub(crate) fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

/// UTF-16 up to its first NUL.
fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// A registry value: its type and its data as UTF-16 units (strings are all this reads).
fn registry_value(root: HKEY, key: &str, name: &str) -> Option<(u32, Vec<u16>)> {
    let (key, name) = (wide(key), wide(name));
    let mut buf = vec![0u16; 256];
    loop {
        let mut kind = 0u32;
        let mut size = (buf.len() * 2) as u32;
        // SAFETY: NUL-terminated names and a buffer of `size` bytes.
        let status = unsafe {
            RegGetValueW(
                root,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_ANY | RRF_NOEXPAND,
                &mut kind,
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        match status {
            ERROR_SUCCESS => {
                buf.truncate((size as usize).div_ceil(2));
                return Some((kind, buf));
            }
            ERROR_MORE_DATA => buf.resize((size as usize).div_ceil(2) + 1, 0),
            _ => return None,
        }
    }
}

/// A string value, environment references expanded where its type asks for that (as .NET's registry reads
/// do).
fn registry_string(root: HKEY, key: &str, name: &str) -> Option<String> {
    let (kind, data) = registry_value(root, key, name)?;
    let text = from_wide(&data);
    Some(if kind == REG_EXPAND_SZ {
        expand(&text)
    } else {
        text
    })
}

/// `%NAME%` references replaced by their values.
fn expand(text: &str) -> String {
    use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
    let source = wide(text);
    let mut buf = vec![0u16; source.len() + 256];
    loop {
        // SAFETY: a NUL-terminated source and a buffer of the length given.
        let needed = unsafe {
            ExpandEnvironmentStringsW(source.as_ptr(), buf.as_mut_ptr(), buf.len() as u32)
        };
        if needed == 0 {
            return text.to_string();
        }
        if needed as usize <= buf.len() {
            return from_wide(&buf);
        }
        buf.resize(needed as usize, 0);
    }
}

/// Windows' build number (19045 for Windows 10 22H2, 22000 and up for Windows 11), as WMI's
/// Win32_OperatingSystem.BuildNumber gives it: from RtlGetVersion, which no compatibility manifest changes.
pub(crate) fn windows_build() -> u32 {
    use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: a structure of the size it says, for the call to fill.
    let status = unsafe { RtlGetVersion(&mut info) };
    if status == 0 { info.dwBuildNumber } else { 0 }
}

/// Whether Windows is 64-bit: always for a 64-bit build of this, and under WOW64 for a 32-bit one.
pub(crate) fn is_64bit_windows() -> bool {
    if cfg!(target_pointer_width = "64") {
        return true;
    }
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, IsWow64Process};
    let mut wow = 0;
    // SAFETY: this process's pseudo handle and a BOOL to fill.
    unsafe { IsWow64Process(GetCurrentProcess(), &mut wow) != 0 && wow != 0 }
}

/// IsProcessorFeaturePresent (39 is AVX, 40 AVX2).
pub(crate) fn processor_feature(feature: u32) -> bool {
    // SAFETY: a plain query.
    unsafe { windows_sys::Win32::System::Threading::IsProcessorFeaturePresent(feature) != 0 }
}

const CPU_KEY: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";

/// The first processor's name as Windows keeps it (WMI's Win32_Processor.Name).
pub(crate) fn cpu_name() -> String {
    registry_string(HKEY_LOCAL_MACHINE, CPU_KEY, "ProcessorNameString").unwrap_or_default()
}

/// The first processor's maker as its CPUID gives it, e.g. GenuineIntel (WMI's Win32_Processor.Manufacturer).
pub(crate) fn cpu_vendor() -> String {
    registry_string(HKEY_LOCAL_MACHINE, CPU_KEY, "VendorIdentifier").unwrap_or_default()
}

/// The logical processors of every processor group (the sum of WMI's NumberOfLogicalProcessors).
pub(crate) fn logical_processors() -> u32 {
    // SAFETY: a plain query; 0xffff is ALL_PROCESSOR_GROUPS.
    unsafe { windows_sys::Win32::System::Threading::GetActiveProcessorCount(0xffff) }
}

/// The physical memory Windows has (WMI's TotalPhysicalMemory) and its commit limit, the memory plus the page
/// file as they are now (WMI's TotalVirtualMemorySize), in bytes.
pub(crate) fn memory() -> (u64, u64) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: a structure of the size it says, for the call to fill.
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
        return (0, 0);
    }
    (status.ullTotalPhys, status.ullTotalPageFile)
}

const MEMORY_KEY: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";

/// Whether Windows manages the page file's size (WMI's AutomaticManagedPagefile): its PagingFiles list then
/// holds `?:\pagefile.sys`, which is what "Automatically manage paging file size for all drives" writes.
pub(crate) fn automatic_pagefile() -> bool {
    let Some((REG_MULTI_SZ, data)) = registry_value(HKEY_LOCAL_MACHINE, MEMORY_KEY, "PagingFiles")
    else {
        return false;
    };
    data.split(|&c| c == 0)
        .map(String::from_utf16_lossy)
        .any(|entry| {
            entry
                .trim_start()
                .to_ascii_lowercase()
                .starts_with(r"?:\pagefile.sys")
        })
}

/// Lets Windows manage the page file from the next restart, as setting AutomaticManagedPagefile does. Needs
/// administrator rights.
pub(crate) fn set_automatic_pagefile() -> std::io::Result<()> {
    let (key, name) = (wide(MEMORY_KEY), wide("PagingFiles"));
    let value: Vec<u16> = r"?:\pagefile.sys".encode_utf16().chain([0, 0]).collect();
    // SAFETY: NUL-terminated names and a REG_MULTI_SZ value with its two closing NULs, its size in bytes.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            REG_MULTI_SZ,
            value.as_ptr().cast(),
            (value.len() * 2) as u32,
        )
    };
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(status as i32))
    }
}

/// The bytes this user may still write on the drive of `root` (e.g. `C:\`), as Get-PSDrive's Free.
pub(crate) fn free_bytes(root: &Path) -> Option<u64> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let root = wide(root);
    let mut free = 0u64;
    // SAFETY: a NUL-terminated path; only the first count is asked for.
    let ok = unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut free, null_mut(), null_mut()) };
    (ok != 0).then_some(free)
}

/// Every process's name (its image name without `.exe`, as Get-Process's ProcessName) and working set, from
/// the same system list Get-Process reads, so no process has to be opened.
pub(crate) fn processes() -> Vec<(String, u64)> {
    use windows_sys::Wdk::System::SystemInformation::{
        NtQuerySystemInformation, SystemProcessInformation,
    };
    use windows_sys::Win32::System::WindowsProgramming::SYSTEM_PROCESS_INFORMATION;
    const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
    // u64s, so the records (aligned to 8 bytes) are aligned in it.
    let mut buf: Vec<u64> = vec![0; 1 << 16];
    loop {
        let mut needed = 0u32;
        let bytes = (buf.len() * 8).min(u32::MAX as usize) as u32;
        // SAFETY: a writable buffer of `bytes` bytes.
        let status = unsafe {
            NtQuerySystemInformation(
                SystemProcessInformation,
                buf.as_mut_ptr().cast(),
                bytes,
                &mut needed,
            )
        };
        if status == STATUS_INFO_LENGTH_MISMATCH {
            buf.resize((needed as usize).max(buf.len() * 8) / 8 * 2, 0);
            continue;
        }
        if status < 0 {
            return Vec::new();
        }
        break;
    }
    let base = buf.as_ptr().cast::<u8>();
    let end = buf.len() * 8;
    let mut out = Vec::new();
    let mut at = 0usize;
    while at + size_of::<SYSTEM_PROCESS_INFORMATION>() <= end {
        // SAFETY: the record lies inside the buffer (checked above); read unaligned to need no more.
        let info =
            unsafe { std::ptr::read_unaligned(base.add(at).cast::<SYSTEM_PROCESS_INFORMATION>()) };
        let name_at = info.ImageName.Buffer as usize;
        let name_len = usize::from(info.ImageName.Length) / 2;
        let inside = name_at >= base as usize && name_at + name_len * 2 <= base as usize + end;
        if !info.ImageName.Buffer.is_null() && inside && name_at.is_multiple_of(2) {
            // SAFETY: the name's units lie inside the buffer and are aligned (checked above).
            let units = unsafe { std::slice::from_raw_parts(info.ImageName.Buffer, name_len) };
            let mut name = String::from_utf16_lossy(units);
            if name.len() > 4 && name[name.len() - 4..].eq_ignore_ascii_case(".exe") {
                name.truncate(name.len() - 4);
            }
            out.push((name, info.WorkingSetSize as u64));
        }
        if info.NextEntryOffset == 0 {
            break;
        }
        at += info.NextEntryOffset as usize;
    }
    out
}

/// Whether this runs with the Administrators group in force (an elevated window), as
/// WindowsPrincipal.IsInRole(Administrator) tells it.
pub(crate) fn runs_as_administrator() -> bool {
    use windows_sys::Win32::Security::{
        CheckTokenMembership, CreateWellKnownSid, SECURITY_MAX_SID_SIZE,
        WinBuiltinAdministratorsSid,
    };
    let mut sid = [0u8; SECURITY_MAX_SID_SIZE as usize];
    let mut size = sid.len() as u32;
    // SAFETY: a buffer of the largest SID's size, that size given.
    if unsafe {
        CreateWellKnownSid(
            WinBuiltinAdministratorsSid,
            null_mut(),
            sid.as_mut_ptr().cast(),
            &mut size,
        )
    } == 0
    {
        return false;
    }
    let mut member = 0;
    // SAFETY: the SID made above; no token means this thread's own.
    unsafe {
        CheckTokenMembership(null_mut(), sid.as_mut_ptr().cast(), &mut member) != 0 && member != 0
    }
}

/// A display adapter as WMI's Win32_VideoController lists it.
#[derive(Debug, Clone)]
pub(crate) struct DisplayDevice {
    /// Its name as Device Manager shows it (`NVIDIA GeForce RTX 3080`).
    pub(crate) name: String,
    /// Its device instance ID (`PCI\VEN_10DE&DEV_2216&...`), WMI's PNPDeviceID.
    pub(crate) pnp_id: String,
    /// Its driver's version as the driver's INF gives it (`32.0.16.2147`).
    pub(crate) driver_version: String,
}

/// The devices of Windows' Display class that are there, read through SetupAPI from the device records WMI's
/// Win32_VideoController reads.
pub(crate) fn display_devices() -> Vec<DisplayDevice> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        DIGCF_PRESENT, GUID_DEVCLASS_DISPLAY, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
        SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDeviceInstanceIdW,
    };
    use windows_sys::Win32::Devices::Properties::{
        DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_DriverVersion,
    };
    // SAFETY: a class GUID, no enumerator and no window; the list is destroyed below.
    let set =
        unsafe { SetupDiGetClassDevsW(&GUID_DEVCLASS_DISPLAY, null(), null_mut(), DIGCF_PRESENT) };
    if set == -1 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for index in 0.. {
        let mut data = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        // SAFETY: the open list and a structure of the size it says.
        if unsafe { SetupDiEnumDeviceInfo(set, index, &mut data) } == 0 {
            break;
        }
        let mut id = vec![0u16; 512];
        let mut needed = 0u32;
        // SAFETY: as above, with a buffer of the length given.
        let ok = unsafe {
            SetupDiGetDeviceInstanceIdW(set, &data, id.as_mut_ptr(), id.len() as u32, &mut needed)
        };
        let pnp_id = if ok != 0 {
            from_wide(&id)
        } else {
            String::new()
        };
        out.push(DisplayDevice {
            name: device_string(set, &data, &DEVPKEY_Device_DeviceDesc).unwrap_or_default(),
            pnp_id,
            driver_version: device_string(set, &data, &DEVPKEY_Device_DriverVersion)
                .unwrap_or_default(),
        });
    }
    // SAFETY: the list opened above, not used after this.
    unsafe { SetupDiDestroyDeviceInfoList(set) };
    out
}

/// A device's string property.
fn device_string(
    set: windows_sys::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    data: &windows_sys::Win32::Devices::DeviceAndDriverInstallation::SP_DEVINFO_DATA,
    key: &windows_sys::Win32::Foundation::DEVPROPKEY,
) -> Option<String> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::SetupDiGetDevicePropertyW;
    use windows_sys::Win32::Devices::Properties::DEVPROP_TYPE_STRING;
    let mut buf = vec![0u16; 256];
    loop {
        let (mut kind, mut needed) = (0u32, 0u32);
        // SAFETY: an open list, one of its devices, a property key and a buffer of the size in bytes given.
        let ok = unsafe {
            SetupDiGetDevicePropertyW(
                set,
                data,
                key,
                &mut kind,
                buf.as_mut_ptr().cast(),
                (buf.len() * 2) as u32,
                &mut needed,
                0,
            )
        };
        if ok != 0 {
            return (kind == DEVPROP_TYPE_STRING).then(|| from_wide(&buf));
        }
        if needed as usize <= buf.len() * 2 {
            return None;
        }
        buf.resize((needed as usize).div_ceil(2), 0);
    }
}

/// Whether Windows' display language is Portuguese (Get-UICulture's name starts with `pt`).
pub(crate) fn ui_is_portuguese() -> bool {
    // SAFETY: a plain query.
    let lang = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    lang & 0x3ff == 0x16
}

/// The user's decimal and thousands separators (Get-Culture's, which "{0:N1}" formats with).
pub(crate) fn number_separators() -> (String, String) {
    use windows_sys::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SDECIMAL, LOCALE_STHOUSAND};
    let get = |what: u32, default: &str| {
        let mut buf = [0u16; 16];
        // SAFETY: no locale name means the user's; a buffer of the length given.
        let n = unsafe { GetLocaleInfoEx(null(), what, buf.as_mut_ptr(), buf.len() as i32) };
        if n > 0 {
            from_wide(&buf)
        } else {
            default.to_string()
        }
    };
    (get(LOCALE_SDECIMAL, "."), get(LOCALE_STHOUSAND, ","))
}

/// PATH as Windows now keeps it for new programs: the machine's then the user's (scripts\setup-pc.ps1's
/// Update-Path), for a tool installed while this runs.
pub(crate) fn registry_path() -> OsString {
    let machine = registry_string(
        HKEY_LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        "Path",
    );
    let user = registry_string(HKEY_CURRENT_USER, "Environment", "Path");
    OsString::from(
        [machine, user]
            .into_iter()
            .flatten()
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(";"),
    )
}

/// Runs `exe` with `parameters` elevated (Windows asks the user) and hidden, and waits for it: its exit code,
/// or an error where it did not start (the user said no, for one).
pub(crate) fn run_elevated_hidden(exe: &Path, parameters: &str) -> std::io::Result<u32> {
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, INFINITE, WaitForSingleObject,
    };
    use windows_sys::Win32::UI::Shell::{
        SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;
    let (file, parameters, verb) = (wide(exe), wide(parameters), wide("runas"));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: parameters.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    // SAFETY: a filled structure whose strings live through the call.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    if info.hProcess.is_null() {
        return Err(std::io::Error::other("no process was started"));
    }
    let mut code = 1u32;
    // SAFETY: the process handle ShellExecuteExW gave (SEE_MASK_NOCLOSEPROCESS), closed once here.
    unsafe {
        WaitForSingleObject(info.hProcess, INFINITE);
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
    }
    Ok(code)
}
