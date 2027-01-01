//! Whether this process runs inside an app package (MSIX), and the way out of it. rustypad is not packaged itself,
//! so a package is always another app's: a program inside it (the Claude desktop app, say) started rustypad, and
//! Windows kept the new process in there. What such a process writes under `%LOCALAPPDATA%`, `%APPDATA%` and HKCU
//! can go to a private copy that only that package sees, and that goes with the app when it is uninstalled.

/// The answer does not change while the process runs; it is asked once.
pub fn is_packaged() -> bool {
    #[cfg(windows)]
    {
        use std::sync::OnceLock;
        use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
        use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
        static PACKAGED: OnceLock<bool> = OnceLock::new();
        *PACKAGED.get_or_init(|| {
            let mut len = 0u32;
            // without a buffer: "too small" when there is a name, APPMODEL_ERROR_NO_PACKAGE when not
            unsafe { GetCurrentPackageFullName(&mut len, None) == ERROR_INSUFFICIENT_BUFFER }
        })
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Starts this program once more outside the package, with the same command line, working folder and environment.
/// The caller then ends. An error outside Windows, where there are no such packages.
pub fn start_outside() -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        outside::start(&std::env::current_exe()?)
    }
    #[cfg(not(windows))]
    {
        anyhow::bail!("only on Windows")
    }
}

#[cfg(windows)]
mod outside {
    use std::os::windows::ffi::OsStrExt as _;
    use std::path::Path;

    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Environment::GetCommandLineW;
    use windows::Win32::System::Threading::{
        CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, InitializeProcThreadAttributeList,
        LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_DESKTOP_APP_POLICY, PROCESS_INFORMATION, STARTUPINFOEXW,
        UpdateProcThreadAttribute,
    };
    use windows::core::{PCWSTR, PWSTR};

    /// `PROCESS_CREATION_DESKTOP_APP_BREAKAWAY_ENABLE_PROCESS_TREE` of winbase.h: the new process and those it starts
    /// leave the package, also when the program that started this one wanted its processes kept in there.
    static BREAKAWAY: u32 = 1;

    pub fn start(program: &Path) -> anyhow::Result<()> {
        let program: Vec<u16> = program.as_os_str().encode_wide().chain(Some(0)).collect();
        // (as it was given, so that nothing has to be quoted again. CreateProcessW may write into it)
        let given = unsafe { GetCommandLineW() };
        let mut command: Vec<u16> = unsafe { given.as_wide() }.iter().copied().chain(Some(0)).collect();

        let mut size = 0;
        // (this first call always fails: it only tells the size)
        let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &mut size) };
        anyhow::ensure!(size > 0, "no size for the attributes");
        // (whole words, as the list holds pointers)
        let mut memory = vec![0_usize; size.div_ceil(size_of::<usize>())];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(memory.as_mut_ptr().cast());
        unsafe { InitializeProcThreadAttributeList(Some(list), 1, None, &mut size) }?;

        let mut start = STARTUPINFOEXW { lpAttributeList: list, ..Default::default() };
        start.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        let mut process = PROCESS_INFORMATION::default();
        let started = unsafe {
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_DESKTOP_APP_POLICY as usize,
                Some((&raw const BREAKAWAY).cast()),
                size_of_val(&BREAKAWAY),
                None,
                None,
            )
            .and_then(|()| {
                CreateProcessW(
                    PCWSTR(program.as_ptr()),
                    Some(PWSTR(command.as_mut_ptr())),
                    None,
                    None,
                    false,
                    EXTENDED_STARTUPINFO_PRESENT,
                    None,
                    PCWSTR::null(),
                    &start.StartupInfo,
                    &mut process,
                )
            })
        };
        unsafe { DeleteProcThreadAttributeList(list) };
        started?;
        unsafe {
            let _ = CloseHandle(process.hThread);
            let _ = CloseHandle(process.hProcess);
        }
        Ok(())
    }
}
