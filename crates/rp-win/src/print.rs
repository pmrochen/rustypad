//! Printing: the printers, what each of them can do, the print job, and Windows' own print dialog.
//!
//! The job draws the pages `rp_core::print` laid out, with GDI: each run of text at its place
//! with each character's width given (`ExtTextOutW`'s `lpDx`), so the printer does not lay the
//! text out again and the paper matches the preview. The printer's settings go through its
//! `DEVMODE`: the driver's own defaults (or what Windows' print dialog returned) with the paper,
//! orientation, copies, colour and two-sided printing of rustypad's dialog on top.
//!
//! A PDF file (File › Export, and "Save to PDF" in Linux's Print dialog) is written by the app itself on
//! both systems (`print/save.rs`, `print/pdf.rs`), with no printer: only so can it have links that are
//! clicked and an outline, and it is much faster than Microsoft Print to PDF. On Linux the same PDF is
//! what goes to a printer, through CUPS (`print/cups.rs`, its command-line tools). Paper numbers are Windows' (`DMPAPER_*`) there too, so the print settings
//! mean the same everywhere.
//!
//! Everything here may block (a network printer can take seconds to answer): call it off the UI
//! thread. On macOS there are no printers yet and printing reports "not available".

use rp_core::print::{Duplex, Face, Item, Paper};

#[derive(Debug, Clone, PartialEq)]
pub struct Printer {
    pub name: String,
    /// The system's default printer.
    pub default: bool,
    /// It writes a file (Microsoft Print to PDF, the XPS writer): the file's name is asked for
    /// before printing (`Job::output`), as its driver cannot ask from the print thread.
    pub to_file: bool,
}

/// What a printer can do.
#[derive(Debug, Clone, PartialEq)]
pub struct Capabilities {
    pub papers: Vec<Paper>,
    /// `Paper::id` of the driver's default paper.
    pub default_paper: u16,
    pub default_landscape: bool,
    pub color: bool,
    pub duplex: bool,
    /// The most copies the driver makes itself (more are printed one after another).
    pub max_copies: u16,
}

/// A print job's settings.
#[derive(Debug, Clone)]
pub struct Job {
    pub printer: String,
    /// The document's name in the printer's queue.
    pub title: String,
    pub paper: u16,
    pub landscape: bool,
    pub copies: u16,
    pub color: bool,
    pub duplex: Duplex,
    /// The fonts the text is in (`Text::font` counts in them).
    pub fonts: Vec<Face>,
    /// The sheet as it lies (after the orientation), in mm: the PDF's page.
    pub sheet_mm: (f32, f32),
    /// The `DEVMODE` Windows' print dialog returned (the driver's own options kept), if it was used.
    pub devmode: Option<Vec<u8>>,
    /// The file a printer of `Printer::to_file` writes.
    pub output: Option<String>,
}

/// What was chosen in Windows' own print dialog.
#[derive(Debug, Clone)]
pub struct SystemChoice {
    pub printer: String,
    pub devmode: Vec<u8>,
    pub paper: u16,
    pub landscape: bool,
    pub copies: u16,
    pub color: bool,
    pub duplex: Duplex,
    /// The pages typed in ("Pages"), 1-based and inclusive; `None` for all of them.
    pub ranges: Option<Vec<(u32, u32)>>,
}

/// Whether printing works here: Windows and Linux (macOS has the stubs below).
pub const AVAILABLE: bool = cfg!(any(windows, all(unix, not(target_os = "macos"))));

/// The name of the destination that saves a PDF file instead of printing (it cannot be a CUPS
/// printer's, which has no spaces). The export goes there; the Print dialog has it on Linux, and shows
/// it in the UI's language.
pub const SAVE_TO_PDF: &str = "Save to PDF";

#[cfg(all(unix, not(target_os = "macos")))]
mod cups;
#[cfg(windows)]
mod dwrite;
#[cfg(all(unix, not(target_os = "macos")))]
mod fonts;
#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(any(windows, all(unix, not(target_os = "macos"))))]
mod nav;
#[cfg(any(windows, all(unix, not(target_os = "macos"))))]
mod pdf;
#[cfg(any(windows, all(unix, not(target_os = "macos"))))]
mod save;

/// What the PDF writer asks of the system: its fonts, and the paper of the user's region.
#[cfg(windows)]
use dwrite::{System, regional_paper};
#[cfg(all(unix, not(target_os = "macos")))]
use linux::{System, regional_paper};

/// The installed printers, the default one first.
pub fn printers() -> Vec<Printer> {
    #[cfg(windows)]
    {
        imp::printers()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux::printers()
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    Vec::new()
}

pub fn capabilities(printer: &str) -> Option<Capabilities> {
    #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
    if printer == SAVE_TO_PDF {
        return Some(save::capabilities(regional_paper()));
    }
    #[cfg(windows)]
    {
        imp::capabilities(printer)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux::capabilities(printer)
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    {
        let _ = printer;
        None
    }
}

/// How close to the paper's edges the printer can print (top, right, bottom, left, in mm), with
/// that paper and orientation.
pub fn min_margins(printer: &str, paper: u16, landscape: bool) -> Option<[f32; 4]> {
    if printer == SAVE_TO_PDF {
        return Some([0.0; 4]);
    }
    #[cfg(windows)]
    {
        imp::min_margins(printer, paper, landscape)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux::min_margins(printer, paper, landscape)
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    {
        let _ = (printer, paper, landscape);
        None
    }
}

/// Prints the sheets (each a list of what is drawn, in mm on the sheet). `Ok(false)`: the user cancelled
/// (Microsoft Print to PDF's file dialog, for one). `done` is told how many sheets are finished, as
/// they are, and `cancelled` asked now and then whether to stop, both on any thread. A job that writes
/// a file leaves the old one as it was unless it comes to its end.
pub fn print(
    job: &Job,
    sheets: &[Vec<Item>],
    done: &(dyn Fn(usize) + Sync),
    cancelled: &(dyn Fn() -> bool + Sync),
) -> anyhow::Result<bool> {
    #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
    if job.printer == SAVE_TO_PDF {
        return save::print(job, sheets, &mut System::default(), done, cancelled);
    }
    #[cfg(windows)]
    {
        imp::print(job, sheets, done, cancelled)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux::print(job, sheets, done, cancelled)
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    {
        let _ = (job, sheets, done, cancelled);
        anyhow::bail!("printing is not available on this system")
    }
}

/// Windows' own print dialog over `owner` (a window handle), set up as `job` (its paper,
/// copies…); `pages` is the document's page count. Blocks until it is closed: `None` when it was
/// cancelled. Runs the dialog on a thread of its own (it needs COM).
pub fn system_dialog(owner: isize, job: &Job, pages: u32) -> Option<SystemChoice> {
    #[cfg(windows)]
    {
        let job = job.clone();
        std::thread::spawn(move || imp::system_dialog(owner, &job, pages)).join().ok().flatten()
    }
    #[cfg(not(windows))]
    {
        let _ = (owner, job, pages);
        None
    }
}

#[cfg(windows)]
mod imp {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    use windows::Win32::Foundation::{COLORREF, GetLastError, GlobalFree, HGLOBAL, HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Graphics::Printing::*;
    use windows::Win32::Storage::Xps::*;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::UI::Controls::Dialogs::*;
    use windows::core::{PCWSTR, PWSTR};

    use rp_core::print::{Color, Picture, Rect, Text};

    use super::dwrite::{Origin, Writer, same_font};
    use super::*;
    use crate::wide;

    // DocumentProperties' modes, and its answer when it worked
    const DM_OUT_BUFFER: u32 = 2;
    const DM_IN_BUFFER: u32 = 8;
    const IDOK: i32 = 1;
    // DEVMODE fields
    const F_ORIENTATION: u32 = 0x1;
    const F_PAPERSIZE: u32 = 0x2;
    const F_COPIES: u32 = 0x100;
    const F_COLOR: u32 = 0x800;
    const F_DUPLEX: u32 = 0x1000;
    const F_COLLATE: u32 = 0x8000;
    const ERROR_CANCELLED: u32 = 1223;

    /// A DEVMODE in memory aligned for it (its driver part follows the public one).
    struct DevMode(Vec<u64>, usize);

    impl DevMode {
        fn from_bytes(b: &[u8]) -> Option<Self> {
            if b.len() < std::mem::size_of::<DEVMODEW>() {
                return None;
            }
            let mut v = vec![0u64; b.len().div_ceil(8)];
            unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), v.as_mut_ptr() as *mut u8, b.len()) };
            Some(Self(v, b.len()))
        }
        fn zeroed(len: usize) -> Self {
            Self(vec![0u64; len.div_ceil(8)], len)
        }
        fn ptr(&self) -> *const DEVMODEW {
            self.0.as_ptr() as *const DEVMODEW
        }
        fn get(&mut self) -> &mut DEVMODEW {
            unsafe { &mut *(self.0.as_mut_ptr() as *mut DEVMODEW) }
        }
    }

    struct Handle(PRINTER_HANDLE);

    impl Handle {
        fn open(name: &[u16]) -> Option<Self> {
            let mut h = PRINTER_HANDLE::default();
            unsafe { OpenPrinterW(PCWSTR(name.as_ptr()), &mut h, None) }.ok()?;
            Some(Self(h))
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            let _ = unsafe { ClosePrinter(self.0) };
        }
    }

    /// The driver's DEVMODE: its defaults, or `base` (validated and completed by the driver).
    fn devmode(name: &[u16], base: Option<&DevMode>) -> Option<DevMode> {
        let h = Handle::open(name)?;
        let size = unsafe { DocumentPropertiesW(None, h.0, PCWSTR(name.as_ptr()), None, None, 0) };
        if size <= 0 {
            return None;
        }
        let mut out = DevMode::zeroed(size as usize);
        let mode = DM_OUT_BUFFER | if base.is_some() { DM_IN_BUFFER } else { 0 };
        let r = unsafe {
            DocumentPropertiesW(None, h.0, PCWSTR(name.as_ptr()), Some(out.0.as_mut_ptr() as *mut DEVMODEW), base.map(DevMode::ptr), mode)
        };
        (r == IDOK).then_some(out)
    }

    pub fn printers() -> Vec<Printer> {
        let default = default_printer();
        let mut needed = 0u32;
        let mut count = 0u32;
        let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
        let _ = unsafe { EnumPrintersW(flags, PCWSTR::null(), 4, None, &mut needed, &mut count) };
        if needed == 0 {
            return Vec::new();
        }
        let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
        let bytes = unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, needed as usize) };
        if unsafe { EnumPrintersW(flags, PCWSTR::null(), 4, Some(bytes), &mut needed, &mut count) }.is_err() {
            return Vec::new();
        }
        let infos = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const PRINTER_INFO_4W, count as usize) };
        let mut list: Vec<Printer> = infos
            .iter()
            .filter_map(|i| unsafe { i.pPrinterName.to_string() }.ok())
            .map(|name| Printer { default: default.as_deref() == Some(name.as_str()), to_file: prints_to_file(&name), name })
            .collect();
        // the default first, then by name
        list.sort_by(|a, b| b.default.cmp(&a.default).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        list
    }

    /// A printer on the "PORTPROMPT:" port asks for a file to write.
    fn prints_to_file(name: &str) -> bool {
        let w = wide(name);
        let Some(h) = Handle::open(&w) else { return false };
        let mut needed = 0u32;
        let _ = unsafe { GetPrinterW(h.0, 5, None, &mut needed) };
        if needed == 0 {
            return false;
        }
        let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
        let bytes = unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, needed as usize) };
        if unsafe { GetPrinterW(h.0, 5, Some(bytes), &mut needed) }.is_err() {
            return false;
        }
        let info = unsafe { &*(buf.as_ptr() as *const PRINTER_INFO_5W) };
        unsafe { info.pPortName.to_string() }.is_ok_and(|port| port.eq_ignore_ascii_case("PORTPROMPT:"))
    }

    fn default_printer() -> Option<String> {
        let mut len = 0u32;
        let _ = unsafe { GetDefaultPrinterW(None, &mut len) };
        if len == 0 {
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        if !unsafe { GetDefaultPrinterW(Some(PWSTR(buf.as_mut_ptr())), &mut len) }.as_bool() {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())]))
    }

    /// `DeviceCapabilitiesW` into a buffer of `T`s (`per` of them per item).
    fn caps<T: Default + Clone>(name: &[u16], cap: PRINTER_DEVICE_CAPABILITIES, per: usize) -> Vec<T> {
        let n = unsafe { DeviceCapabilitiesW(PCWSTR(name.as_ptr()), PCWSTR::null(), cap, None, None) };
        if n <= 0 {
            return Vec::new();
        }
        let mut buf = vec![T::default(); n as usize * per];
        let got =
            unsafe { DeviceCapabilitiesW(PCWSTR(name.as_ptr()), PCWSTR::null(), cap, Some(PWSTR(buf.as_mut_ptr() as *mut u16)), None) };
        if got <= 0 {
            return Vec::new();
        }
        buf.truncate(got as usize * per);
        buf
    }

    pub fn capabilities(printer: &str) -> Option<Capabilities> {
        let name = wide(printer);
        let ids: Vec<u16> = caps(&name, DC_PAPERS, 1);
        let names: Vec<u16> = caps(&name, DC_PAPERNAMES, 64);
        let sizes: Vec<i32> = caps(&name, DC_PAPERSIZE, 2);
        let papers: Vec<Paper> = ids
            .iter()
            .enumerate()
            .filter_map(|(i, &id)| {
                let n = names.get(i * 64..i * 64 + 64)?;
                let n = String::from_utf16_lossy(&n[..n.iter().position(|&c| c == 0).unwrap_or(64)]);
                let (w, h) = (*sizes.get(i * 2)?, *sizes.get(i * 2 + 1)?);
                (w > 0 && h > 0).then(|| Paper { id, name: n.trim().to_string(), width_mm: w as f32 / 10.0, height_mm: h as f32 / 10.0 })
            })
            .collect();
        let mut dm = devmode(&name, None)?;
        let d = dm.get();
        let (paper, landscape) = unsafe { (d.Anonymous1.Anonymous1.dmPaperSize as u16, d.Anonymous1.Anonymous1.dmOrientation == 2) };
        let one = |cap| unsafe { DeviceCapabilitiesW(PCWSTR(name.as_ptr()), PCWSTR::null(), cap, None, None) };
        Some(Capabilities {
            default_paper: if papers.iter().any(|p| p.id == paper) { paper } else { papers.first().map_or(paper, |p| p.id) },
            papers,
            default_landscape: landscape,
            color: one(DC_COLORDEVICE) == 1,
            duplex: one(DC_DUPLEX) == 1,
            max_copies: one(DC_COPIES).clamp(1, 9999) as u16,
        })
    }

    /// The job's DEVMODE: the driver's (or the system dialog's) with the job's choices on top.
    fn job_devmode(name: &[u16], job: &Job) -> Option<DevMode> {
        let base = job.devmode.as_deref().and_then(DevMode::from_bytes);
        let mut dm = devmode(name, base.as_ref())?;
        let d = dm.get();
        let caps_copies = unsafe { DeviceCapabilitiesW(PCWSTR(name.as_ptr()), PCWSTR::null(), DC_COPIES, None, None) };
        d.dmFields.0 |= F_ORIENTATION | F_PAPERSIZE | F_COLOR | F_DUPLEX;
        d.Anonymous1.Anonymous1.dmOrientation = if job.landscape { 2 } else { 1 };
        if job.paper != 0 {
            d.Anonymous1.Anonymous1.dmPaperSize = job.paper as i16;
        }
        d.dmColor = DEVMODE_COLOR(if job.color { 2 } else { 1 });
        d.dmDuplex = DEVMODE_DUPLEX(match job.duplex {
            Duplex::Off => 1,
            Duplex::Long => 2,
            Duplex::Short => 3,
        });
        if caps_copies >= job.copies as i32 {
            d.dmFields.0 |= F_COPIES | F_COLLATE;
            d.Anonymous1.Anonymous1.dmCopies = job.copies as i16;
            d.dmCollate = DEVMODE_COLLATE(1);
        } else {
            d.Anonymous1.Anonymous1.dmCopies = 1;
        }
        // the driver checks the choices (a paper it does not have, say)
        devmode(name, Some(&dm))
    }

    pub fn min_margins(printer: &str, paper: u16, landscape: bool) -> Option<[f32; 4]> {
        let name = wide(printer);
        let job = Job {
            printer: printer.into(),
            title: String::new(),
            paper,
            landscape,
            copies: 1,
            color: true,
            duplex: Duplex::Off,
            fonts: Vec::new(),
            sheet_mm: (0.0, 0.0),
            devmode: None,
            output: None,
        };
        let dm = job_devmode(&name, &job)?;
        let dc = unsafe { CreateICW(windows::core::w!("WINSPOOL"), PCWSTR(name.as_ptr()), PCWSTR::null(), Some(dm.ptr())) };
        if dc.is_invalid() {
            return None;
        }
        let g = |i| unsafe { GetDeviceCaps(Some(dc), i) } as f32;
        let (dx, dy) = (g(LOGPIXELSX), g(LOGPIXELSY));
        let (ox, oy) = (g(PHYSICALOFFSETX), g(PHYSICALOFFSETY));
        let (pw, ph) = (g(PHYSICALWIDTH), g(PHYSICALHEIGHT));
        let (w, h) = (g(HORZRES), g(VERTRES));
        let _ = unsafe { DeleteDC(dc) };
        if dx <= 0.0 || dy <= 0.0 {
            return None;
        }
        let mm = |v: f32, dpi: f32| (v / dpi * 25.4).max(0.0);
        Some([mm(oy, dy), mm(pw - ox - w, dx), mm(ph - oy - h, dy), mm(ox, dx)])
    }

    /// Whether the job's file can be written. When it cannot (another program holds the old PDF open,
    /// a read-only folder), the printer's driver gives no error: it asks for another file in a window
    /// of its own, and the caller would then name the wrong file.
    fn check_writable(path: &str) -> anyhow::Result<()> {
        use std::fs::OpenOptions;
        let result = match OpenOptions::new().write(true).open(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                OpenOptions::new().write(true).create_new(true).open(path).map(drop).and_then(|()| std::fs::remove_file(path))
            }
            other => other.map(drop),
        };
        result.map_err(|e| anyhow::anyhow!("{path}: {e}"))
    }

    pub fn print(
        job: &Job,
        sheets: &[Vec<Item>],
        done: &(dyn Fn(usize) + Sync),
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> anyhow::Result<bool> {
        let Some(path) = &job.output else { return send(job, None, sheets, done, cancelled) };
        check_writable(path)?;
        // written beside the file, under another name, and put in its place at the end: the driver
        // empties its file at the start and needs minutes for a long document, which may be cancelled
        let (path, part) = (Path::new(path), part_file(Path::new(path)));
        let mut result = send(job, Some(part.as_deref().unwrap_or(path)), sheets, done, cancelled);
        let Some(part) = part else { return result };
        if matches!(result, Ok(true)) {
            result = put_in_place(&part, path, cancelled).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()));
            if matches!(result, Ok(true)) {
                return result;
            }
        }
        if let Err(e) = patiently(|| std::fs::remove_file(&part)) {
            log::warn!("print: the unfinished file stays: {e}");
        }
        result
    }

    /// The finished `part` becomes the file `path`. Where another program holds the old file open so that
    /// it can be written but not replaced, the PDF is written into it. `Ok(false)`: cancelled meanwhile, or
    /// as the spooler finished, and the old file is as it was.
    fn put_in_place(part: &Path, path: &Path, cancelled: &(dyn Fn() -> bool + Sync)) -> std::io::Result<bool> {
        let replaced = patiently(|| if cancelled() { Ok(false) } else { std::fs::rename(part, path).map(|()| true) });
        if let Ok(replaced) = replaced {
            return Ok(replaced);
        }
        let pdf = std::fs::read(part)?;
        if cancelled() {
            return Ok(false);
        }
        std::fs::write(path, pdf)?;
        let _ = std::fs::remove_file(part);
        Ok(true)
    }

    /// An empty file beside `path` for the driver to write. `None` where the folder takes no new files:
    /// the driver then writes into the file that is there.
    fn part_file(path: &Path) -> Option<PathBuf> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let name = path.file_name()?.to_string_lossy();
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let part = path.with_file_name(format!(".{name}.{}-{n}.tmp", std::process::id()));
        std::fs::File::create(&part).ok().map(|_| part)
    }

    /// Tries `f` again for a few seconds while the spooler still holds the file.
    fn patiently<T>(f: impl Fn() -> std::io::Result<T>) -> std::io::Result<T> {
        for _ in 0..50 {
            match f() {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(e),
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
                ok => return ok,
            }
        }
        f()
    }

    /// `print` into the file `output`, or on paper.
    fn send(
        job: &Job,
        output: Option<&Path>,
        sheets: &[Vec<Item>],
        done: &(dyn Fn(usize) + Sync),
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> anyhow::Result<bool> {
        let name = wide(&job.printer);
        let dm = job_devmode(&name, job).ok_or_else(|| anyhow::anyhow!("the printer {} is not available", job.printer))?;
        let driver_copies = unsafe { dm.ptr().as_ref().map_or(1, |d| d.Anonymous1.Anonymous1.dmCopies.max(1)) } as u16;
        // copies the driver cannot make are printed one after another
        let rounds = if driver_copies >= job.copies { 1 } else { job.copies.max(1) };
        let dc = unsafe { CreateDCW(windows::core::w!("WINSPOOL"), PCWSTR(name.as_ptr()), PCWSTR::null(), Some(dm.ptr())) };
        if dc.is_invalid() {
            anyhow::bail!("couldn't open the printer {}", job.printer);
        }
        let result = draw(dc, job, output, sheets, rounds, done, cancelled);
        let _ = unsafe { DeleteDC(dc) };
        result
    }

    fn draw(
        dc: HDC,
        job: &Job,
        output: Option<&Path>,
        sheets: &[Vec<Item>],
        rounds: u16,
        done: &(dyn Fn(usize) + Sync),
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> anyhow::Result<bool> {
        let g = |i| unsafe { GetDeviceCaps(Some(dc), i) } as f32;
        let (dpi_x, dpi_y) = (g(LOGPIXELSX).max(1.0), g(LOGPIXELSY).max(1.0));
        let (off_x, off_y) = (g(PHYSICALOFFSETX), g(PHYSICALOFFSETY));
        let title = wide(&job.title);
        let to = output.map(|o| wide(&o.display().to_string()));
        let info = DOCINFOW {
            cbSize: std::mem::size_of::<DOCINFOW>() as i32,
            lpszDocName: PCWSTR(title.as_ptr()),
            lpszOutput: to.as_ref().map_or(PCWSTR::null(), |o| PCWSTR(o.as_ptr())),
            ..Default::default()
        };
        let id = unsafe { StartDocW(dc, &info) };
        if id <= 0 {
            let err = unsafe { GetLastError() };
            if err.0 == ERROR_CANCELLED {
                return Ok(false);
            }
            anyhow::bail!("{}", windows::core::Error::from(err.to_hresult()).message());
        }
        let mut fonts = Fonts {
            dc,
            families: job.fonts.iter().map(|f| gdi_family(dc, f)).collect(),
            made: HashMap::new(),
            others: Vec::new(),
            writer: None,
        };
        let mut result = (|| -> anyhow::Result<bool> {
            unsafe {
                SetBkMode(dc, TRANSPARENT);
                SetTextAlign(dc, TA_BASELINE | TA_LEFT | TA_NOUPDATECP);
                SetStretchBltMode(dc, HALFTONE);
                let _ = SetBrushOrgEx(dc, 0, 0, None);
            }
            let page = PageDc { dc, dpi: (dpi_x, dpi_y), off: (off_x, off_y), color: job.color };
            for round in 0..rounds as usize {
                for (n, sheet) in sheets.iter().enumerate() {
                    if cancelled() {
                        return Ok(false);
                    }
                    if unsafe { StartPage(dc) } <= 0 {
                        anyhow::bail!("the printer did not take the page");
                    }
                    for (i, item) in sheet.iter().enumerate() {
                        match item {
                            Item::Text(t) => page.text(t, &mut fonts, &job.fonts, &sheet[..i]),
                            Item::Fill { rect, color, radius } => page.fill(rect, *color, *radius),
                            Item::Frame { rect, width, color, radius } => page.frame(rect, *width, *color, *radius),
                            Item::Line { points, width, color } => page.line(points, *width, *color),
                            Item::Picture { rect, picture } => page.picture(rect, picture),
                            Item::Link { .. } | Item::Place { .. } | Item::Heading { .. } => {}
                        }
                    }
                    if unsafe { EndPage(dc) } <= 0 {
                        anyhow::bail!("the printer did not take the page");
                    }
                    // (all the copies together are the job's sheets once)
                    if output.is_none() {
                        done((round * sheets.len() + n + 1) / rounds as usize);
                    }
                }
            }
            Ok(true)
        })();
        unsafe {
            SelectObject(dc, GetStockObject(SYSTEM_FONT));
            for f in fonts.made.into_values().chain(fonts.others.into_iter().map(|f| f.2)) {
                let _ = DeleteObject(f.into());
            }
            if matches!(result, Ok(true)) {
                if output.is_some() {
                    let printed = |n: usize| done((n / rounds as usize).min(sheets.len()));
                    result = end_file(dc, id as u32, &job.printer, printed, cancelled);
                } else {
                    EndDoc(dc);
                }
            } else {
                AbortDoc(dc);
            }
        }
        result
    }

    /// `EndDoc` for a job that writes a file: it returns once the file is there. That takes most of the
    /// time (Microsoft Print to PDF took 199 s for 1,100 pages that were sent in 5 s), so meanwhile the
    /// spooler is asked how many pages it has finished, and told to delete the job when it is cancelled:
    /// `EndDoc` returns then too. `Ok(false)`: it was deleted.
    fn end_file(
        dc: HDC,
        id: u32,
        printer: &str,
        printed: impl Fn(usize) + Sync,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> anyhow::Result<bool> {
        let (ended, end) = std::sync::mpsc::channel::<()>();
        let (printed, deleted) = (&printed, &AtomicBool::new(false));
        let ended_well = std::thread::scope(|s| {
            s.spawn(move || {
                let Some(h) = Handle::open(&wide(printer)) else { return };
                while end.recv_timeout(Duration::from_millis(250)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                    if cancelled() && unsafe { SetJobW(h.0, id, 0, None, JOB_CONTROL_DELETE) }.as_bool() {
                        deleted.store(true, Ordering::Relaxed);
                        break;
                    }
                    // (none once the job has left the queue)
                    match pages_printed(&h, id) {
                        // (still 0 while the driver starts)
                        Some(0) => {}
                        Some(n) => printed(n as usize),
                        None => break,
                    }
                }
            });
            let result = unsafe { EndDoc(dc) };
            drop(ended);
            result > 0
        });
        if deleted.load(Ordering::Relaxed) {
            return Ok(false);
        }
        anyhow::ensure!(ended_well, "the printer did not write the file");
        Ok(true)
    }

    fn pages_printed(printer: &Handle, id: u32) -> Option<u32> {
        let mut size = 0u32;
        let _ = unsafe { GetJobW(printer.0, id, 1, None, &mut size) };
        if size == 0 {
            return None;
        }
        // (aligned for the structure at its start)
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        let bytes = unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, size as usize) };
        unsafe { GetJobW(printer.0, id, 1, Some(bytes), &mut size) }.ok().ok()?;
        Some(unsafe { (*(buf.as_ptr() as *const JOB_INFO_1W)).PagesPrinted })
    }

    /// The fonts made so far, by the document's font and the height.
    struct Fonts {
        dc: HDC,
        /// Each font's family and weight for GDI.
        families: Vec<(Vec<u16>, i32)>,
        made: HashMap<(usize, i32), HFONT>,
        /// The fonts letters were taken from that the document's do not have, by name and height.
        others: Vec<(LOGFONTW, i32, HFONT)>,
        /// Made for the first text that may need it; `None` inside where the system has none.
        writer: Option<Option<Writer>>,
    }

    impl Fonts {
        fn select(&mut self, ix: usize, italic: bool, height: i32) {
            let Some((family, weight)) = self.families.get(ix) else { return };
            let font = *self.made.entry((ix, height)).or_insert_with(|| unsafe {
                CreateFontW(
                    -height,
                    0,
                    0,
                    0,
                    *weight,
                    italic as u32,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_TT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    DEFAULT_QUALITY,
                    0,
                    PCWSTR(family.as_ptr()),
                )
            });
            unsafe { SelectObject(self.dc, font.into()) };
        }

        fn select_other(&mut self, lf: &LOGFONTW, height: i32) {
            let known = self.others.iter().find(|(l, h, _)| *h == height && same_font(l, lf)).map(|f| f.2);
            let font = known.unwrap_or_else(|| {
                let made = unsafe { CreateFontIndirectW(&LOGFONTW { lfHeight: -height, lfWidth: 0, ..*lf }) };
                self.others.push((*lf, height, made));
                made
            });
            unsafe { SelectObject(self.dc, font.into()) };
        }
    }

    fn right_to_left(c: char) -> bool {
        matches!(c as u32, 0x590..=0x8FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
    }

    /// The part of a picture that is not `back`: cut to it, its left and top returned; `None` when
    /// there is nothing.
    fn crop(p: &mut Picture, back: Color) -> Option<(usize, usize)> {
        let w = p.width as usize;
        let px = p.rgb.as_chunks::<3>().0;
        let drawn = |i: usize| px[i] != [back.0, back.1, back.2];
        let rows = px.len() / w;
        let top = (0..rows).find(|y| (0..w).any(|x| drawn(y * w + x)))?;
        let bottom = (0..rows).rfind(|y| (0..w).any(|x| drawn(y * w + x)))?;
        let left = (0..w).find(|x| (top..=bottom).any(|y| drawn(y * w + x)))?;
        let right = (0..w).rfind(|x| (top..=bottom).any(|y| drawn(y * w + x)))?;
        let rgb = (top..=bottom).flat_map(|y| px[y * w + left..=y * w + right].as_flattened().iter().copied()).collect();
        *p = Picture { width: (right - left + 1) as u32, height: (bottom - top + 1) as u32, rgb };
        Some((left, top))
    }

    /// A font's family as GDI knows it. GDI's families have a regular and a bold only: a semibold is
    /// a family of its own ("Segoe UI Semibold"), and asked of "Segoe UI" it would be the bold.
    fn gdi_family(dc: HDC, f: &Face) -> (Vec<u16>, i32) {
        if f.weight == 600 {
            let name = format!("{} Semibold", f.family);
            if installed(dc, &name) {
                return (wide(&name), 600);
            }
        }
        (wide(&f.family), f.weight as i32)
    }

    fn installed(dc: HDC, family: &str) -> bool {
        unsafe extern "system" fn found(
            _: *const LOGFONTW,
            _: *const TEXTMETRICW,
            _: u32,
            seen: windows::Win32::Foundation::LPARAM,
        ) -> i32 {
            unsafe { *(seen.0 as *mut bool) = true };
            0
        }
        let mut lf = LOGFONTW { lfCharSet: DEFAULT_CHARSET, ..Default::default() };
        let name: Vec<u16> = family.encode_utf16().collect();
        // (a longer name cannot be a GDI family)
        if name.len() >= lf.lfFaceName.len() {
            return false;
        }
        lf.lfFaceName[..name.len()].copy_from_slice(&name);
        let mut seen = false;
        unsafe { EnumFontFamiliesExW(dc, &lf, Some(found), windows::Win32::Foundation::LPARAM(&mut seen as *mut bool as isize), 0) };
        seen
    }

    /// A page being drawn: millimetres on the sheet to the printer's dots.
    struct PageDc {
        dc: HDC,
        dpi: (f32, f32),
        /// The corner of the printable area on the sheet, in dots.
        off: (f32, f32),
        color: bool,
    }

    fn colorref(c: Color) -> COLORREF {
        COLORREF(c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16)
    }

    impl PageDc {
        fn x(&self, mm: f32) -> i32 {
            (mm / 25.4 * self.dpi.0 - self.off.0).round() as i32
        }

        fn y(&self, mm: f32) -> i32 {
            (mm / 25.4 * self.dpi.1 - self.off.1).round() as i32
        }

        /// A length in dots, at least one.
        fn dots(&self, mm: f32) -> i32 {
            (mm / 25.4 * self.dpi.0).round().max(1.0) as i32
        }

        fn rect(&self, r: &Rect) -> RECT {
            let (left, top) = (self.x(r.x), self.y(r.y));
            RECT { left, top, right: self.x(r.x + r.w).max(left + 1), bottom: self.y(r.y + r.h).max(top + 1) }
        }

        /// `under` is what the sheet has so far (an emoji is drawn on what is behind it).
        fn text(&self, t: &Text, fonts: &mut Fonts, faces: &[Face], under: &[Item]) {
            let height = (t.size / 25.4 * self.dpi.1).round().max(1.0) as i32;
            // each UTF-16 unit's advance, from the layout's positions (rounding does not add up)
            let mut units: Vec<u16> = Vec::with_capacity(t.text.len());
            let mut dx: Vec<i32> = Vec::with_capacity(t.text.len());
            let (mut at, mut placed) = (0.0f32, 0i32);
            for (c, adv) in t.text.chars().zip(&t.advances) {
                at += adv / 25.4 * self.dpi.0;
                let step = at.round() as i32 - placed;
                placed += step;
                let mut b = [0u16; 2];
                let enc = c.encode_utf16(&mut b);
                units.extend_from_slice(enc);
                dx.push(step);
                if enc.len() == 2 {
                    dx.push(0);
                }
            }
            if units.is_empty() {
                return;
            }
            let Some(face) = faces.get(t.font) else { return };
            let left = self.x(t.x);
            // letters a font may not have: DirectWrite says where they come from. Right-to-left text is
            // one stretch: cut up, its parts would have to change places.
            let other = t.text.chars().any(|c| c >= '\u{0900}') && !t.text.chars().any(right_to_left);
            let writer = if other { fonts.writer.get_or_insert_with(Writer::new).as_ref() } else { None };
            let parts = writer.map_or_else(|| vec![(0..units.len(), Origin::Own)], |w| w.fonts(&units, face));
            for (range, from) in parts {
                let x = left + dx[..range.start].iter().sum::<i32>();
                let (units, dx) = (&units[range.clone()], &dx[range]);
                match from {
                    Origin::Own => fonts.select(t.font, face.italic, height),
                    Origin::Other(lf) => fonts.select_other(&lf, height),
                    Origin::Emoji => {
                        let width = dx.iter().sum::<i32>();
                        if self.emoji(t, units, (x, width), height, fonts, face, under) {
                            continue;
                        }
                        fonts.select(t.font, face.italic, height);
                    }
                }
                unsafe {
                    SetTextColor(self.dc, colorref(t.color.ink(self.color)));
                    let _ = ExtTextOutW(
                        self.dc,
                        x,
                        self.y(t.baseline),
                        ETO_OPTIONS(0),
                        None,
                        PCWSTR(units.as_ptr()),
                        units.len() as u32,
                        Some(dx.as_ptr()),
                    );
                }
            }
        }

        /// Emoji as a picture with their colours, as large as the printer's dots allow.
        #[allow(clippy::too_many_arguments)]
        fn emoji(&self, t: &Text, units: &[u16], (x, width): (i32, i32), height: i32, fonts: &Fonts, face: &Face, under: &[Item]) -> bool {
            let Some(Some(writer)) = &fonts.writer else { return false };
            // (a little room around: a sign may reach over its place; drawn on a plain background)
            let pad = height / 8;
            let (w, above, below) = (width + 2 * pad, height * 5 / 4, height / 2);
            let middle = (t.x + t.advances.iter().sum::<f32>() / 2.0, t.baseline - t.size * 0.3);
            let back = under
                .iter()
                .rev()
                .find_map(|i| match i {
                    Item::Fill { rect: r, color, .. } if (r.x..r.x + r.w).contains(&middle.0) && (r.y..r.y + r.h).contains(&middle.1) => {
                        Some(*color)
                    }
                    _ => None,
                })
                .unwrap_or(Color::WHITE);
            let Some(mut p) = writer.draw(units, face, height as f32, (w, above + below), above as f32, pad as f32, t.color, back) else {
                return false;
            };
            // cut to what is drawn, so that nothing beside it is covered
            let Some(bounds) = crop(&mut p, back) else { return true };
            let y = self.y(t.baseline) - above;
            let to = RECT {
                left: x - pad + bounds.0 as i32,
                top: y + bounds.1 as i32,
                right: x - pad + bounds.0 as i32 + p.width as i32,
                bottom: y + bounds.1 as i32 + p.height as i32,
            };
            self.bits(&to, &p);
            true
        }

        /// Draws with a pen and a brush of its own.
        fn with(&self, pen: HPEN, brush: HBRUSH, draw: impl FnOnce()) {
            unsafe {
                let old_pen = SelectObject(self.dc, pen.into());
                let old_brush = SelectObject(self.dc, brush.into());
                draw();
                SelectObject(self.dc, old_pen);
                SelectObject(self.dc, old_brush);
                // (deleting a stock object does nothing)
                let _ = DeleteObject(pen.into());
                let _ = DeleteObject(brush.into());
            }
        }

        fn fill(&self, r: &Rect, color: Color, radius: f32) {
            let color = colorref(color.paint(self.color));
            let to = self.rect(r);
            unsafe {
                if radius <= 0.0 {
                    let brush = CreateSolidBrush(color);
                    FillRect(self.dc, &to, brush);
                    let _ = DeleteObject(brush.into());
                    return;
                }
                let round = self.dots(radius * 2.0);
                // (without an outline RoundRect leaves out the last column and row)
                let pen = HPEN(GetStockObject(NULL_PEN).0);
                self.with(pen, CreateSolidBrush(color), || {
                    let _ = RoundRect(self.dc, to.left, to.top, to.right + 1, to.bottom + 1, round, round);
                });
            }
        }

        fn pen(&self, width: f32, color: Color, style: PEN_STYLE) -> HPEN {
            let brush = LOGBRUSH { lbStyle: BS_SOLID, lbColor: colorref(color.paint(self.color)), lbHatch: 0 };
            unsafe { ExtCreatePen(PS_GEOMETRIC | PS_SOLID | style, self.dots(width) as u32, &brush, None) }
        }

        fn frame(&self, r: &Rect, width: f32, color: Color, radius: f32) {
            let to = self.rect(r);
            let pen = self.pen(width, color, PS_INSIDEFRAME | PS_JOIN_MITER);
            let hollow = unsafe { HBRUSH(GetStockObject(NULL_BRUSH).0) };
            self.with(pen, hollow, || unsafe {
                if radius > 0.0 {
                    let round = self.dots(radius * 2.0);
                    let _ = RoundRect(self.dc, to.left, to.top, to.right, to.bottom, round, round);
                } else {
                    let _ = Rectangle(self.dc, to.left, to.top, to.right, to.bottom);
                }
            });
        }

        fn line(&self, points: &[(f32, f32)], width: f32, color: Color) {
            let points: Vec<POINT> = points.iter().map(|p| POINT { x: self.x(p.0), y: self.y(p.1) }).collect();
            let hollow = unsafe { HBRUSH(GetStockObject(NULL_BRUSH).0) };
            self.with(self.pen(width, color, PS_ENDCAP_ROUND | PS_JOIN_ROUND), hollow, || unsafe {
                let _ = Polyline(self.dc, &points);
            });
        }

        fn picture(&self, r: &Rect, p: &Picture) {
            self.bits(&self.rect(r), p);
        }

        fn bits(&self, to: &RECT, p: &Picture) {
            let (w, h) = (p.width as usize, p.height as usize);
            if w == 0 || h == 0 || p.rgb.len() < w * h * 3 {
                return;
            }
            // blue, green, red, each row filled up to four bytes, the last row first (which every
            // driver takes)
            let stride = (w * 3).next_multiple_of(4);
            let mut bits = vec![0u8; stride * h];
            for (row, out) in p.rgb.chunks_exact(w * 3).take(h).rev().zip(bits.chunks_exact_mut(stride)) {
                for (px, out) in row.as_chunks::<3>().0.iter().zip(out.as_chunks_mut::<3>().0) {
                    let c = Color(px[0], px[1], px[2]).paint(self.color);
                    out.copy_from_slice(&[c.2, c.1, c.0]);
                }
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: h as i32,
                    biPlanes: 1,
                    biBitCount: 24,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            unsafe {
                StretchDIBits(
                    self.dc,
                    to.left,
                    to.top,
                    to.right - to.left,
                    to.bottom - to.top,
                    0,
                    0,
                    w as i32,
                    h as i32,
                    Some(bits.as_ptr() as *const _),
                    &info,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
            }
        }
    }

    /// DEVNAMES for the printer: the driver, the device and the port, each a string after the
    /// header's four offsets (in characters).
    fn devnames(printer: &str) -> HGLOBAL {
        let mut v: Vec<u16> = vec![4, 0, 0, 0];
        v.extend(wide("winspool"));
        v[1] = v.len() as u16;
        v.extend(wide(printer));
        v[2] = v.len() as u16;
        v.push(0);
        unsafe {
            let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, v.len() * 2) else { return HGLOBAL::default() };
            let p = GlobalLock(h) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(v.as_ptr(), p, v.len());
                let _ = GlobalUnlock(h);
            }
            h
        }
    }

    fn global_from(dm: &DevMode) -> HGLOBAL {
        unsafe {
            let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, dm.1) else { return HGLOBAL::default() };
            let p = GlobalLock(h) as *mut u8;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(dm.ptr() as *const u8, p, dm.1);
                let _ = GlobalUnlock(h);
            }
            h
        }
    }

    pub fn system_dialog(owner: isize, job: &Job, pages: u32) -> Option<SystemChoice> {
        let name = wide(&job.printer);
        let dm = job_devmode(&name, job);
        let _com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let mut ranges = [PRINTPAGERANGE { nFromPage: 1, nToPage: pages.max(1) }; 16];
        let mut pd = PRINTDLGEXW {
            lStructSize: std::mem::size_of::<PRINTDLGEXW>() as u32,
            hwndOwner: HWND(owner as *mut core::ffi::c_void),
            hDevMode: dm.as_ref().map(global_from).unwrap_or_default(),
            hDevNames: if job.printer.is_empty() { HGLOBAL::default() } else { devnames(&job.printer) },
            Flags: PD_NOSELECTION | PD_NOCURRENTPAGE | PD_USEDEVMODECOPIESANDCOLLATE,
            nPageRanges: 0,
            nMaxPageRanges: ranges.len() as u32,
            lpPageRanges: ranges.as_mut_ptr(),
            nMinPage: 1,
            nMaxPage: pages.max(1),
            nCopies: job.copies.max(1) as u32,
            nStartPage: START_PAGE_GENERAL,
            ..Default::default()
        };
        let ok = unsafe { PrintDlgExW(&mut pd) }.is_ok() && pd.dwResultAction == PD_RESULT_PRINT;
        let choice = if ok { read_choice(&pd, &ranges) } else { None };
        unsafe {
            if !pd.hDevMode.is_invalid() {
                let _ = GlobalFree(Some(pd.hDevMode));
            }
            if !pd.hDevNames.is_invalid() {
                let _ = GlobalFree(Some(pd.hDevNames));
            }
            if _com.is_ok() {
                CoUninitialize();
            }
        }
        choice
    }

    fn read_choice(pd: &PRINTDLGEXW, ranges: &[PRINTPAGERANGE]) -> Option<SystemChoice> {
        unsafe {
            let names = GlobalLock(pd.hDevNames) as *const u16;
            if names.is_null() {
                return None;
            }
            let off = *names.add(1) as usize;
            let mut len = 0;
            while *names.add(off + len) != 0 {
                len += 1;
            }
            let printer = String::from_utf16_lossy(std::slice::from_raw_parts(names.add(off), len));
            let _ = GlobalUnlock(pd.hDevNames);
            let p = GlobalLock(pd.hDevMode) as *const u8;
            if p.is_null() {
                return None;
            }
            let d = &*(p as *const DEVMODEW);
            let size = (d.dmSize as usize + d.dmDriverExtra as usize).min(GlobalSize(pd.hDevMode));
            let devmode = std::slice::from_raw_parts(p, size).to_vec();
            let a = d.Anonymous1.Anonymous1;
            let choice = SystemChoice {
                printer,
                paper: a.dmPaperSize as u16,
                landscape: a.dmOrientation == 2,
                copies: a.dmCopies.max(1) as u16,
                color: d.dmColor.0 != 1,
                duplex: match d.dmDuplex.0 {
                    2 => Duplex::Long,
                    3 => Duplex::Short,
                    _ => Duplex::Off,
                },
                devmode,
                ranges: (pd.Flags.0 & PD_PAGENUMS.0 != 0)
                    .then(|| ranges[..pd.nPageRanges as usize].iter().map(|r| (r.nFromPage, r.nToPage)).collect()),
            };
            let _ = GlobalUnlock(pd.hDevMode);
            Some(choice)
        }
    }
}
