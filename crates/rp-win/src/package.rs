//! Whether this process runs inside an app package (MSIX). rustypad is not packaged itself, so a
//! package is always another app's: a program inside it (the Claude desktop app, say) started
//! rustypad, and Windows kept the new process in there. What such a process writes under
//! `%LOCALAPPDATA%`, `%APPDATA%` and HKCU can go to a private copy only that package sees.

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
