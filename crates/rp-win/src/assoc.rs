//! "Open text and code files with rustypad": a per-user registration (HKCU, no administrator
//! rights). rustypad gets a ProgID, appears in "Open with" for each extension, and is listed in
//! Settings > Apps > Default apps. Windows does not let a program make itself the default
//! silently, so the last step (picking rustypad as the default) is the user's, on that page.
//! On Linux the same switch adds the text MIME types to rustypad's applications menu entry
//! (`desktop`): rustypad appears in "Open with", where the file manager can make it the default.

#[cfg(windows)]
const PROGID: &str = "rustypad.document";
#[cfg(windows)]
const CAPABILITIES: &str = r"Software\rustypad\Capabilities";
pub const APP_NAME: &str = "rustypad";

/// Whether the registration is there.
pub fn is_registered() -> bool {
    #[cfg(windows)]
    {
        windows_registry::CURRENT_USER.open(format!(r"Software\Classes\{PROGID}\shell\open\command")).is_ok()
    }
    #[cfg(not(windows))]
    {
        // Linux: the applications menu entry lists the text MIME types
        crate::desktop::lists_mime_types()
    }
}

/// Registers `exe` for `extensions` (without dots).
pub fn register(exe: &std::path::Path, extensions: &[&str], description: &str) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        use windows_registry::CURRENT_USER as HKCU;
        let exe = exe.display().to_string();
        let open = format!("\"{exe}\" \"%1\"");
        let icon = format!("\"{exe}\",0");
        let prog = HKCU.create(format!(r"Software\Classes\{PROGID}"))?;
        prog.set_string("", "Text Document (rustypad)")?;
        prog.set_string("FriendlyTypeName", "Text Document")?;
        HKCU.create(format!(r"Software\Classes\{PROGID}\DefaultIcon"))?.set_string("", &icon)?;
        HKCU.create(format!(r"Software\Classes\{PROGID}\shell\open\command"))?.set_string("", &open)?;
        let app = r"Software\Classes\Applications\rustypad.exe";
        HKCU.create(format!(r"{app}\shell\open\command"))?.set_string("", &open)?;
        HKCU.create(app)?.set_string("FriendlyAppName", APP_NAME)?;
        let supported = HKCU.create(format!(r"{app}\SupportedTypes"))?;
        let caps = HKCU.create(CAPABILITIES)?;
        caps.set_string("ApplicationName", APP_NAME)?;
        caps.set_string("ApplicationDescription", description)?;
        caps.set_string("ApplicationIcon", &icon)?;
        let fa = HKCU.create(format!(r"{CAPABILITIES}\FileAssociations"))?;
        for ext in extensions {
            let dot = format!(".{ext}");
            HKCU.create(format!(r"Software\Classes\{dot}\OpenWithProgids"))?.set_string(PROGID, "")?;
            supported.set_string(&dot, "")?;
            fa.set_string(&dot, PROGID)?;
        }
        HKCU.create(r"Software\RegisteredApplications")?.set_string(APP_NAME, CAPABILITIES)?;
        notify_shell();
        Ok(())
    }
    #[cfg(not(windows))]
    {
        // Linux: the applications menu entry lists the text MIME types (rp_core::desktop_entry),
        // with the program the desktop starts (the AppImage, not the binary inside it)
        let _ = (exe, extensions, description);
        if cfg!(target_os = "macos") { anyhow::bail!("not available on this system") } else { crate::desktop::set_mime_types(true) }
    }
}

/// Removes everything [`register`] wrote.
pub fn unregister(extensions: &[&str]) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        use windows_registry::CURRENT_USER as HKCU;
        for ext in extensions {
            if let Ok(k) = HKCU.open(format!(r"Software\Classes\.{ext}\OpenWithProgids")) {
                let _ = k.remove_value(PROGID);
            }
        }
        let _ = HKCU.remove_tree(format!(r"Software\Classes\{PROGID}"));
        let _ = HKCU.remove_tree(r"Software\Classes\Applications\rustypad.exe");
        let _ = HKCU.remove_tree(r"Software\rustypad");
        if let Ok(k) = HKCU.open(r"Software\RegisteredApplications") {
            let _ = k.remove_value(APP_NAME);
        }
        notify_shell();
        Ok(())
    }
    #[cfg(not(windows))]
    {
        // Linux: the menu entry without its MIME types
        let _ = extensions;
        if cfg!(target_os = "macos") { Ok(()) } else { crate::desktop::set_mime_types(false) }
    }
}

/// Settings > Apps > Default apps, at rustypad's page.
pub fn open_default_apps() {
    #[cfg(windows)]
    crate::system::open_url(&format!("ms-settings:defaultapps?registeredAppUser={APP_NAME}"));
}

#[cfg(windows)]
fn notify_shell() {
    use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}
