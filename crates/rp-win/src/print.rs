//! Printing: the printers, what each of them can do, the print job, and Windows' own print dialog.
//!
//! The job draws the pages `rp_core::print` laid out, with GDI: each run of text at its place
//! with each character's width given (`ExtTextOutW`'s `lpDx`), so the printer does not lay the
//! text out again and the paper matches the preview. The printer's settings go through its
//! `DEVMODE`: the driver's own defaults (or what Windows' print dialog returned) with the paper,
//! orientation, copies, colour and two-sided printing of rustypad's dialog on top.
//!
//! On Linux the pages are made into a PDF (`print/pdf.rs`) and handed to CUPS (`print/cups.rs`,
//! through its command-line tools); a "Save to PDF" destination writes the same PDF to a file and
//! works without CUPS. Paper numbers are Windows' (`DMPAPER_*`) there too, so the print settings
//! mean the same everywhere.
//!
//! Everything here may block (a network printer can take seconds to answer): call it off the UI
//! thread. On macOS there are no printers yet and printing reports "not available".

use rp_core::print::{Duplex, Paper, Text};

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
    pub font: String,
    pub font_weight: u16,
    /// The sheet as it lies (after the orientation), in mm: the PDF's page (Linux).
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

/// The name of the destination that saves a PDF file instead of printing (Linux; it cannot be a
/// CUPS printer's, which has no spaces). The dialog shows it in the UI's language.
pub const SAVE_TO_PDF: &str = "Save to PDF";

#[cfg(all(unix, not(target_os = "macos")))]
mod cups;
#[cfg(all(unix, not(target_os = "macos")))]
mod fonts;
#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(all(unix, not(target_os = "macos")))]
mod pdf;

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

/// The printer that saves a PDF file (File › Export): "Save to PDF" on Linux, Microsoft Print to PDF
/// on Windows, or another PDF printer that takes the file's name when that one was removed (it is
/// an optional feature of Windows). `None` when there is none.
pub fn pdf_printer() -> Option<String> {
    #[cfg(windows)]
    {
        imp::pdf_printer()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Some(SAVE_TO_PDF.to_string())
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    None
}

/// How close to the paper's edges the printer can print (top, right, bottom, left, in mm), with
/// that paper and orientation.
pub fn min_margins(printer: &str, paper: u16, landscape: bool) -> Option<[f32; 4]> {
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

/// Prints the sheets (each a list of runs, in mm on the sheet). `Ok(false)`: the user cancelled
/// (Microsoft Print to PDF's file dialog, for one).
pub fn print(job: &Job, sheets: &[Vec<Text>]) -> anyhow::Result<bool> {
    #[cfg(windows)]
    {
        imp::print(job, sheets)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux::print(job, sheets)
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    {
        let _ = (job, sheets);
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

    use windows::Win32::Foundation::{COLORREF, GetLastError, GlobalFree, HGLOBAL, HWND};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Graphics::Printing::*;
    use windows::Win32::Storage::Xps::*;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::UI::Controls::Dialogs::*;
    use windows::core::{PCWSTR, PWSTR};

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

    pub fn pdf_printer() -> Option<String> {
        // (its name is the same in every language of Windows; asked for first, as listing the
        // printers opens each of them, and one on the network can be slow to answer)
        const MICROSOFT: &str = "Microsoft Print to PDF";
        if prints_to_file(MICROSOFT) {
            return Some(MICROSOFT.to_string());
        }
        printers().into_iter().find(|p| p.to_file && p.name.to_lowercase().contains("pdf")).map(|p| p.name)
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
            font: String::new(),
            font_weight: 400,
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

    pub fn print(job: &Job, sheets: &[Vec<Text>]) -> anyhow::Result<bool> {
        if let Some(path) = &job.output {
            check_writable(path)?;
        }
        let name = wide(&job.printer);
        let dm = job_devmode(&name, job).ok_or_else(|| anyhow::anyhow!("the printer {} is not available", job.printer))?;
        let driver_copies = unsafe { dm.ptr().as_ref().map_or(1, |d| d.Anonymous1.Anonymous1.dmCopies.max(1)) } as u16;
        // copies the driver cannot make are printed one after another
        let rounds = if driver_copies >= job.copies { 1 } else { job.copies.max(1) };
        let dc = unsafe { CreateDCW(windows::core::w!("WINSPOOL"), PCWSTR(name.as_ptr()), PCWSTR::null(), Some(dm.ptr())) };
        if dc.is_invalid() {
            anyhow::bail!("couldn't open the printer {}", job.printer);
        }
        let result = draw(dc, job, sheets, rounds);
        let _ = unsafe { DeleteDC(dc) };
        result
    }

    fn draw(dc: HDC, job: &Job, sheets: &[Vec<Text>], rounds: u16) -> anyhow::Result<bool> {
        let g = |i| unsafe { GetDeviceCaps(Some(dc), i) } as f32;
        let (dpi_x, dpi_y) = (g(LOGPIXELSX).max(1.0), g(LOGPIXELSY).max(1.0));
        let (off_x, off_y) = (g(PHYSICALOFFSETX), g(PHYSICALOFFSETY));
        let x_of = |mm: f32| mm / 25.4 * dpi_x - off_x;
        let y_of = |mm: f32| mm / 25.4 * dpi_y - off_y;
        let title = wide(&job.title);
        let output = job.output.as_deref().map(wide);
        let info = DOCINFOW {
            cbSize: std::mem::size_of::<DOCINFOW>() as i32,
            lpszDocName: PCWSTR(title.as_ptr()),
            lpszOutput: output.as_ref().map_or(PCWSTR::null(), |o| PCWSTR(o.as_ptr())),
            ..Default::default()
        };
        if unsafe { StartDocW(dc, &info) } <= 0 {
            let err = unsafe { GetLastError() };
            if err.0 == ERROR_CANCELLED {
                return Ok(false);
            }
            anyhow::bail!("{}", windows::core::Error::from(err.to_hresult()).message());
        }
        let face = wide(&job.font);
        let mut fonts: HashMap<i32, HFONT> = HashMap::new();
        let result = (|| -> anyhow::Result<bool> {
            unsafe {
                SetBkMode(dc, TRANSPARENT);
                SetTextAlign(dc, TA_BASELINE | TA_LEFT | TA_NOUPDATECP);
            }
            for _ in 0..rounds {
                for sheet in sheets {
                    if unsafe { StartPage(dc) } <= 0 {
                        anyhow::bail!("the printer did not take the page");
                    }
                    for t in sheet {
                        let height = (t.size / 25.4 * dpi_y).round().max(1.0) as i32;
                        let font = *fonts.entry(height).or_insert_with(|| unsafe {
                            CreateFontW(
                                -height,
                                0,
                                0,
                                0,
                                job.font_weight as i32,
                                0,
                                0,
                                0,
                                DEFAULT_CHARSET,
                                OUT_TT_PRECIS,
                                CLIP_DEFAULT_PRECIS,
                                DEFAULT_QUALITY,
                                0,
                                PCWSTR(face.as_ptr()),
                            )
                        });
                        let grey = t.muted && job.color;
                        unsafe {
                            SelectObject(dc, font.into());
                            SetTextColor(dc, COLORREF(if grey { 0x0060_6060 } else { 0 }));
                        }
                        // each UTF-16 unit's advance, from the layout's positions (rounding does not add up)
                        let mut units: Vec<u16> = Vec::with_capacity(t.text.len());
                        let mut dx: Vec<i32> = Vec::with_capacity(t.text.len());
                        let x0 = x_of(t.x);
                        let (mut at, mut placed) = (0.0f32, 0i32);
                        for (c, adv) in t.text.chars().zip(&t.advances) {
                            at += adv / 25.4 * dpi_x;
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
                            continue;
                        }
                        unsafe {
                            let _ = ExtTextOutW(
                                dc,
                                x0.round() as i32,
                                y_of(t.baseline).round() as i32,
                                ETO_OPTIONS(0),
                                None,
                                PCWSTR(units.as_ptr()),
                                units.len() as u32,
                                Some(dx.as_ptr()),
                            );
                        }
                    }
                    if unsafe { EndPage(dc) } <= 0 {
                        anyhow::bail!("the printer did not take the page");
                    }
                }
            }
            Ok(true)
        })();
        unsafe {
            SelectObject(dc, GetStockObject(SYSTEM_FONT));
            for f in fonts.into_values() {
                let _ = DeleteObject(f.into());
            }
            if result.is_ok() {
                EndDoc(dc);
            } else {
                AbortDoc(dc);
            }
        }
        result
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
