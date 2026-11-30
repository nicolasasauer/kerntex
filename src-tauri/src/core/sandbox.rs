//! Runs the TeX engine in a Windows AppContainer, so a document can't read or
//! write the user's files outside the project.
//!
//! TeX can open any path: `\openout` to an absolute path or `../..`, `\input`
//! or `\openin` of anything the user can read. Tectonic has no switch to stop
//! that (`--untrusted` only disables shell escape), and scanning the source
//! is easily fooled. An AppContainer is enforced by Windows itself: the
//! engine sees only what is granted to the container's SID.
//!
//! * the project folder: read
//! * the build folder (`.kerntex/out`): read and write
//! * Tectonic's package cache: read and write
//! * the network (to download packages): the `internetClient` capability
//!
//! Like every AppContainer it can still read what Windows opens to all apps:
//! system files and fonts, Program Files, not the user's profile.
//!
//! Tectonic also looks up the roaming AppData folder at start-up (for its
//! config file) and exits if it can't. Windows only answers that lookup when
//! the caller may read the folder's attributes, so the container gets exactly
//! that on `AppData\Roaming` itself: not its contents, not its sub-folders.
//! If Tectonic's own config folder exists, the container may read it.
//!
//! The grants are access entries for the container's SID on those folders.
//! They give nothing to other programs and stay in place for the next build.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{
    CloseHandle, LocalFree, SetHandleInformation, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HANDLE, HANDLE_FLAG_INHERIT, HLOCAL, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::{
    GetEffectiveRightsFromAclW, GetNamedSecurityInfoW, SetEntriesInAclW, SetNamedSecurityInfoW, EXPLICIT_ACCESS_W, GRANT_ACCESS,
    NO_MULTIPLE_TRUSTEE, SE_FILE_OBJECT, TRUSTEE_IS_SID, TRUSTEE_IS_WELL_KNOWN_GROUP, TRUSTEE_W,
};
use windows_sys::Win32::Security::Isolation::{CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName};
use windows_sys::Win32::Security::{
    CopySid, CreateWellKnownSid, FreeSid, GetLengthSid, GetSecurityDescriptorControl, InitializeSecurityDescriptor, SetFileSecurityW,
    SetSecurityDescriptorControl, SetSecurityDescriptorDacl, WinCapabilityInternetClientSid, ACL, DACL_SECURITY_INFORMATION,
    NO_INHERITANCE, PSECURITY_DESCRIPTOR, PSID, SECURITY_CAPABILITIES, SECURITY_DESCRIPTOR, SECURITY_MAX_SID_SIZE, SE_DACL_AUTO_INHERITED,
    SE_DACL_PROTECTED, SID_AND_ATTRIBUTES, SUB_CONTAINERS_AND_OBJECTS_INHERIT,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_READ_ATTRIBUTES, SYNCHRONIZE,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::SystemServices::SECURITY_DESCRIPTOR_REVISION;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess, InitializeProcThreadAttributeList, TerminateProcess,
    UpdateProcThreadAttribute, WaitForSingleObject, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, EXTENDED_STARTUPINFO_PRESENT,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
    STARTF_USESTDHANDLES, STARTUPINFOEXW,
};
use windows_sys::Win32::UI::Shell::{FOLDERID_RoamingAppData, SHGetKnownFolderPath};

const CONTAINER: &str = "KernTeX.TeXEngine";
/// `SE_GROUP_ENABLED` (winnt.h): the capability is in effect.
const SE_GROUP_ENABLED: u32 = 0x4;
const READ: u32 = FILE_GENERIC_READ | FILE_GENERIC_EXECUTE;
const MODIFY: u32 = FILE_GENERIC_READ | FILE_GENERIC_WRITE | FILE_GENERIC_EXECUTE | DELETE;
/// Enough for Windows to confirm a folder exists, nothing more.
const ATTRIBUTES: u32 = FILE_READ_ATTRIBUTES | SYNCHRONIZE;

/// Set to `off` to run the engine without the sandbox (for documents that
/// must read files outside the project).
pub const DISABLE_VAR: &str = "KERNTEX_ENGINE_SANDBOX";

pub fn disabled_by_user() -> bool {
    std::env::var(DISABLE_VAR).is_ok_and(|v| v.eq_ignore_ascii_case("off") || v == "0")
}

/// What the engine may touch.
pub struct Policy<'a> {
    pub read: Vec<&'a Path>,
    pub write: Vec<&'a Path>,
    /// The engine executable, granted read and execute if needed.
    pub program: &'a Path,
}

/// A process started in the container.
pub struct Child {
    process: OwnedHandle,
    pid: u32,
    pub stdout: Option<io::PipeReader>,
    pub stderr: Option<io::PipeReader>,
}

impl Child {
    pub fn id(&self) -> u32 {
        self.pid
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        let h = self.process.as_raw_handle() as HANDLE;
        // SAFETY: `h` is a live process handle owned by `self`.
        unsafe {
            if WaitForSingleObject(h, 0) != WAIT_OBJECT_0 {
                return Ok(None);
            }
            let mut code = 0u32;
            if GetExitCodeProcess(h, &mut code) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Some(ExitStatus::from_raw(code)))
        }
    }

    pub fn kill(&mut self) {
        // SAFETY: as above. Fails harmlessly if the process has already ended.
        unsafe { TerminateProcess(self.process.as_raw_handle() as HANDLE, 1) };
    }
}

/// The container's SID, created once per run of the app.
fn container_sid() -> Result<PSID, String> {
    static SID: OnceLock<Result<Vec<u8>, String>> = OnceLock::new();
    let sid = SID.get_or_init(|| {
        let name = wide(CONTAINER);
        let display = wide("KernTeX TeX engine");
        let mut sid: PSID = std::ptr::null_mut();
        // SAFETY: valid NUL-terminated strings; `sid` receives a SID we free below.
        unsafe {
            let hr = CreateAppContainerProfile(name.as_ptr(), display.as_ptr(), display.as_ptr(), std::ptr::null(), 0, &mut sid);
            if hr == hresult_from_win32(ERROR_ALREADY_EXISTS) {
                let hr = DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut sid);
                if hr < 0 {
                    return Err(format!("couldn't look up the sandbox profile (0x{hr:08x})"));
                }
            } else if hr < 0 {
                return Err(format!("couldn't create the sandbox profile (0x{hr:08x})"));
            }
            let len = GetLengthSid(sid);
            let mut buf = vec![0u8; len as usize];
            let ok = CopySid(len, buf.as_mut_ptr().cast(), sid);
            FreeSid(sid);
            if ok == 0 {
                return Err("couldn't copy the sandbox SID".into());
            }
            Ok(buf)
        }
    });
    // The buffer lives in the static for the rest of the program.
    sid.as_ref().map(|b| b.as_ptr() as PSID).map_err(Clone::clone)
}

fn hresult_from_win32(code: u32) -> i32 {
    ((code & 0xFFFF) | 0x8007_0000) as i32
}

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// Gives the container `mask` on `path` (and, for folders, everything in it),
/// unless it already has it.
fn grant(path: &Path, sid: PSID, mask: u32) -> Result<(), String> {
    set_grant(path, sid, mask, true)
}

/// Gives the container `mask` on `path` alone: the entry isn't inherited, and
/// nothing below `path` is visited (unlike `SetNamedSecurityInfoW`, which
/// re-applies inheritance to every existing file under a folder).
fn grant_here(path: &Path, sid: PSID, mask: u32) -> Result<(), String> {
    set_grant(path, sid, mask, false)
}

fn set_grant(path: &Path, sid: PSID, mask: u32, inheritable: bool) -> Result<(), String> {
    let name = wide(path);
    let trustee = TRUSTEE_W {
        pMultipleTrustee: std::ptr::null_mut(),
        MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
        TrusteeForm: TRUSTEE_IS_SID,
        TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
        ptstrName: sid as *mut u16,
    };
    let fail = |what: &str, code: u32| format!("couldn't {what} for {} (error {code})", path.display());
    // SAFETY: Win32 security calls with valid pointers; every allocation they return is freed with LocalFree.
    unsafe {
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let err = GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut sd,
        );
        if err != ERROR_SUCCESS {
            return Err(fail("read the permissions", err));
        }
        let mut rights = 0u32;
        let have = GetEffectiveRightsFromAclW(dacl, &trustee, &mut rights) == ERROR_SUCCESS && rights & mask == mask;
        let result = if have {
            Ok(())
        } else {
            let inherit = if inheritable && path.is_dir() { SUB_CONTAINERS_AND_OBJECTS_INHERIT } else { NO_INHERITANCE };
            let entry =
                EXPLICIT_ACCESS_W { grfAccessPermissions: mask, grfAccessMode: GRANT_ACCESS, grfInheritance: inherit, Trustee: trustee };
            let mut new_acl: *mut ACL = std::ptr::null_mut();
            let err = SetEntriesInAclW(1, &entry, dacl, &mut new_acl);
            if err != ERROR_SUCCESS {
                Err(fail("prepare the permissions", err))
            } else if !inheritable {
                let result = set_dacl_here(&name, sd, new_acl).map_err(|code| fail("set the permissions", code));
                LocalFree(new_acl as HLOCAL);
                result
            } else {
                let err = SetNamedSecurityInfoW(
                    name.as_ptr(),
                    SE_FILE_OBJECT,
                    DACL_SECURITY_INFORMATION,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    new_acl,
                    std::ptr::null(),
                );
                LocalFree(new_acl as HLOCAL);
                if err == ERROR_SUCCESS {
                    Ok(())
                } else {
                    Err(fail("set the permissions", err))
                }
            }
        };
        LocalFree(sd as HLOCAL);
        result
    }
}

/// Writes `dacl` to the file or folder `name` without touching what's in it,
/// keeping the inheritance flags of its current descriptor `old`.
///
/// # Safety
/// `name` is NUL-terminated, `old` a valid descriptor and `dacl` a valid ACL.
unsafe fn set_dacl_here(name: &[u16], old: PSECURITY_DESCRIPTOR, dacl: *mut ACL) -> Result<(), u32> {
    let last_error = || io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
    let mut control = 0u16;
    let mut revision = 0u32;
    if GetSecurityDescriptorControl(old, &mut control, &mut revision) == 0 {
        return Err(last_error());
    }
    let mut sd: SECURITY_DESCRIPTOR = std::mem::zeroed();
    let psd = (&mut sd as *mut SECURITY_DESCRIPTOR).cast();
    let keep = SE_DACL_AUTO_INHERITED | SE_DACL_PROTECTED;
    if InitializeSecurityDescriptor(psd, SECURITY_DESCRIPTOR_REVISION) == 0
        || SetSecurityDescriptorDacl(psd, 1, dacl, 0) == 0
        || SetSecurityDescriptorControl(psd, keep, control & keep) == 0
        || SetFileSecurityW(name.as_ptr(), DACL_SECURITY_INFORMATION, psd) == 0
    {
        return Err(last_error());
    }
    Ok(())
}

/// The user's roaming AppData folder, as Windows reports it to this process.
fn roaming_app_data() -> Option<PathBuf> {
    let mut p = std::ptr::null_mut();
    // SAFETY: `p` receives a string we free with CoTaskMemFree, even on failure.
    unsafe {
        let hr = SHGetKnownFolderPath(&FOLDERID_RoamingAppData, 0, std::ptr::null_mut(), &mut p);
        let path = (hr == 0).then(|| {
            let len = (0..).take_while(|&i| *p.add(i) != 0).count();
            PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(p, len)))
        });
        CoTaskMemFree(p.cast());
        path
    }
}

/// Lets Tectonic find its AppData folders at start-up (see the module docs).
fn allow_app_data_lookup(sid: PSID) -> Result<(), String> {
    let roaming = roaming_app_data().ok_or("couldn't find the AppData folder")?;
    grant_here(&roaming, sid, ATTRIBUTES)?;
    // Where Tectonic 0.17 reads config.toml (a missing folder is fine).
    let config = roaming.join("TectonicProject").join("Tectonic");
    if config.is_dir() {
        grant(&config, sid, READ)?;
    }
    Ok(())
}

/// Grants what `policy` allows and starts `cmd` (program, arguments, working
/// folder and environment) inside the container.
pub fn spawn(cmd: &Command, policy: &Policy) -> Result<Child, String> {
    let sid = container_sid()?;
    for dir in &policy.write {
        std::fs::create_dir_all(dir).map_err(|e| format!("couldn't create {}: {e}", dir.display()))?;
    }
    for p in &policy.read {
        grant(p, sid, READ)?;
    }
    for p in &policy.write {
        grant(p, sid, MODIFY)?;
    }
    allow_app_data_lookup(sid)?;
    // Installed engines are usually readable by all apps already; a copy in a
    // private folder (a development build) needs the grant.
    if grant(policy.program, sid, READ).is_err() {
        // Starting it will report the real problem.
    }
    launch(cmd, sid).map_err(|e| format!("couldn't start the engine in the sandbox: {e}"))
}

fn launch(cmd: &Command, sid: PSID) -> io::Result<Child> {
    let (out_r, out_w) = io::pipe()?;
    let (err_r, err_w) = io::pipe()?;
    let stdin: OwnedHandle = std::fs::File::open("NUL")?.into();
    let out_w: OwnedHandle = out_w.into();
    let err_w: OwnedHandle = err_w.into();
    let handles: [HANDLE; 3] = [stdin.as_raw_handle() as HANDLE, out_w.as_raw_handle() as HANDLE, err_w.as_raw_handle() as HANDLE];
    for h in handles {
        // SAFETY: live handles owned above. Only these three are passed on (handle list below).
        if unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
            return Err(io::Error::last_os_error());
        }
    }

    let mut internet = [0u8; SECURITY_MAX_SID_SIZE as usize];
    let mut size = SECURITY_MAX_SID_SIZE;
    // SAFETY: buffer of the documented maximum SID size.
    if unsafe { CreateWellKnownSid(WinCapabilityInternetClientSid, std::ptr::null_mut(), internet.as_mut_ptr().cast(), &mut size) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut capabilities = [SID_AND_ATTRIBUTES { Sid: internet.as_mut_ptr().cast(), Attributes: SE_GROUP_ENABLED }];
    let security = SECURITY_CAPABILITIES {
        AppContainerSid: sid,
        Capabilities: capabilities.as_mut_ptr(),
        CapabilityCount: capabilities.len() as u32,
        Reserved: 0,
    };

    let mut list_size = 0usize;
    // SAFETY: the first call only asks for the size.
    unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 2, 0, &mut list_size) };
    let mut list_buf = vec![0u64; list_size.div_ceil(8)];
    let list = list_buf.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
    // SAFETY: `list` points to `list_size` bytes; the values it refers to
    // (`security`, `handles`) outlive the CreateProcessW call below.
    unsafe {
        if InitializeProcThreadAttributeList(list, 2, 0, &mut list_size) == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    let result = (|| unsafe {
        if UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
            (&security as *const SECURITY_CAPABILITIES).cast(),
            size_of::<SECURITY_CAPABILITIES>(),
            std::ptr::null_mut(),
            std::ptr::null(),
        ) == 0
            || UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                handles.as_ptr().cast(),
                size_of_val(&handles),
                std::ptr::null_mut(),
                std::ptr::null(),
            ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut si: STARTUPINFOEXW = std::mem::zeroed();
        si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        si.StartupInfo.hStdInput = handles[0];
        si.StartupInfo.hStdOutput = handles[1];
        si.StartupInfo.hStdError = handles[2];
        si.lpAttributeList = list;

        let program = wide(cmd.get_program());
        let mut line = wide(command_line(cmd));
        let env = environment(cmd);
        let cwd = cmd.get_current_dir().map(wide);
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        if CreateProcessW(
            program.as_ptr(),
            line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
            env.as_ptr().cast(),
            cwd.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
            &si.StartupInfo,
            &mut pi,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        CloseHandle(pi.hThread);
        Ok((OwnedHandle::from_raw_handle(pi.hProcess as _), pi.dwProcessId))
    })();
    // SAFETY: initialized above.
    unsafe { DeleteProcThreadAttributeList(list) };
    let (process, pid) = result?;
    // The child has its own copies; ours must close so reading ends at its exit.
    drop((stdin, out_w, err_w));
    Ok(Child { process, pid, stdout: Some(out_r), stderr: Some(err_r) })
}

/// The program and its arguments, quoted the way the C runtime splits them.
fn command_line(cmd: &Command) -> OsString {
    let mut line = OsString::new();
    quote(cmd.get_program(), true, &mut line);
    for arg in cmd.get_args() {
        line.push(" ");
        quote(arg, false, &mut line);
    }
    line
}

fn quote(arg: &OsStr, always: bool, out: &mut OsString) {
    let s: Vec<u16> = arg.encode_wide().collect();
    let needs = always || s.is_empty() || s.iter().any(|&c| c == b' ' as u16 || c == b'\t' as u16 || c == b'"' as u16);
    if !needs {
        out.push(arg);
        return;
    }
    let mut buf: Vec<u16> = vec![b'"' as u16];
    let mut backslashes = 0;
    for &c in &s {
        if c == b'\\' as u16 {
            backslashes += 1;
        } else {
            if c == b'"' as u16 {
                // Backslashes before a quote are doubled, and the quote escaped.
                buf.extend(std::iter::repeat_n(b'\\' as u16, backslashes + 1));
            }
            backslashes = 0;
        }
        buf.push(c);
    }
    // Backslashes before the closing quote are doubled.
    buf.extend(std::iter::repeat_n(b'\\' as u16, backslashes));
    buf.push(b'"' as u16);
    use std::os::windows::ffi::OsStringExt;
    out.push(OsString::from_wide(&buf));
}

/// This process's environment with the command's changes, as a sorted block.
fn environment(cmd: &Command) -> Vec<u16> {
    let mut vars: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    for (k, v) in cmd.get_envs() {
        vars.retain(|(name, _)| !name.eq_ignore_ascii_case(k));
        if let Some(v) = v {
            vars.push((k.to_owned(), v.to_owned()));
        }
    }
    vars.sort_by_key(|(k, _)| k.to_string_lossy().to_uppercase());
    let mut block = Vec::new();
    for (k, v) in vars {
        block.extend(k.encode_wide());
        block.push(b'=' as u16);
        block.extend(v.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

/// The engine's TEMP folder: inside the build folder, which it may write.
pub fn temp_dir(out_dir: &Path) -> PathBuf {
    out_dir.join("tmp")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_like_the_c_runtime() {
        let mut c = Command::new(r"C:\Program Files\t.exe");
        c.args(["-X", "a b", r#"say "hi""#, r"dir\", ""]);
        assert_eq!(command_line(&c), OsString::from(r#""C:\Program Files\t.exe" -X "a b" "say \"hi\"" dir\ """#));
        let mut c = Command::new("t.exe");
        c.arg(r"with space\");
        assert_eq!(command_line(&c), OsString::from(r#""t.exe" "with space\\""#));
    }

    /// Child half of `known_folders_resolve_inside_the_sandbox`: prints what
    /// Windows answers for the folders Tectonic looks up at start-up.
    #[test]
    #[ignore = "run inside the sandbox by known_folders_resolve_inside_the_sandbox"]
    fn known_folders_probe() {
        use windows_sys::Win32::System::Com::CoTaskMemFree;
        use windows_sys::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_RoamingAppData, SHGetKnownFolderPath, KF_FLAG_DONT_VERIFY};
        for (name, id) in [("local", &FOLDERID_LocalAppData), ("roaming", &FOLDERID_RoamingAppData)] {
            for flags in [0, KF_FLAG_DONT_VERIFY as u32] {
                let mut p = std::ptr::null_mut();
                // SAFETY: `p` receives a string we free with CoTaskMemFree.
                let hr = unsafe { SHGetKnownFolderPath(id, flags as _, std::ptr::null_mut(), &mut p) };
                let path = if hr == 0 {
                    let len = (0..).take_while(|&i| unsafe { *p.add(i) } != 0).count();
                    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len) })
                } else {
                    String::new()
                };
                unsafe { CoTaskMemFree(p.cast()) };
                println!("PROBE {name} flags={flags:#x} hr={hr:#010x} path={path}");
            }
        }
    }

    /// Tectonic 0.17 exits at start-up unless both AppData folders resolve.
    #[test]
    fn known_folders_resolve_inside_the_sandbox() {
        if disabled_by_user() {
            return;
        }
        let exe = std::env::current_exe().unwrap();
        let dir = std::env::temp_dir().join(format!("kerntex-probe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cmd = Command::new(&exe);
        cmd.args(["--exact", "core::sandbox::tests::known_folders_probe", "--ignored", "--nocapture", "--test-threads=1"])
            .current_dir(&dir);
        let policy = Policy { read: vec![], write: vec![dir.as_path()], program: &exe };
        let mut child = spawn(&cmd, &policy).unwrap();
        let mut out = String::new();
        io::Read::read_to_string(child.stdout.as_mut().unwrap(), &mut out).unwrap();
        while child.try_wait().unwrap().is_none() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        std::fs::remove_dir_all(&dir).ok();
        eprintln!("{out}");
        for name in ["local", "roaming"] {
            assert!(out.contains(&format!("PROBE {name} flags=0x0 hr=0x00000000")), "{name} doesn't resolve:\n{out}");
        }
    }

    #[test]
    fn environment_applies_changes() {
        let mut c = Command::new("x");
        c.env("KERNTEX_TEST_VAR", "1").env_remove("PATH");
        let block = String::from_utf16_lossy(&environment(&c));
        assert!(block.contains("KERNTEX_TEST_VAR=1\0"));
        assert!(!block.split('\0').any(|v| v.to_uppercase().starts_with("PATH=")));
        assert!(block.ends_with("\0\0"));
    }
}
