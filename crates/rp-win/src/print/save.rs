//! "Save to PDF": the destination that writes a PDF file itself (`pdf`), on Windows and Linux, with no
//! printer. File › Export › PDF Document goes there, and on Linux it is one of the Print dialog's.

use rp_core::print::{Item, standard_papers};

use super::pdf::{self, Doc};
use super::{Capabilities, Job};

/// `regional`: the paper the user's region uses.
pub fn capabilities(regional: u16) -> Capabilities {
    let papers = standard_papers();
    Capabilities {
        default_paper: if papers.iter().any(|p| p.id == regional) { regional } else { papers[0].id },
        papers,
        default_landscape: false,
        color: true,
        duplex: false,
        max_copies: 1,
    }
}

/// The job's sheets as a PDF. `None`: cancelled.
pub fn render(
    job: &Job,
    sheets: &[Vec<Item>],
    fonts: &mut dyn pdf::Fonts,
    done: &(dyn Fn(usize) + Sync),
    cancelled: &(dyn Fn() -> bool + Sync),
) -> anyhow::Result<Option<Vec<u8>>> {
    let started = std::time::Instant::now();
    let doc = Doc { title: &job.title, sheet_mm: job.sheet_mm, color: job.color, faces: &job.fonts };
    let data = pdf::write(&doc, sheets, fonts, done, cancelled)?;
    // (looked at once more: nothing has been written or sent so far)
    let data = data.filter(|_| !cancelled());
    if let Some(data) = &data {
        log::info!("print: {} sheets as a PDF of {} KB in {:?}", sheets.len(), data.len() / 1024, started.elapsed());
    }
    Ok(data)
}

/// Writes the job's file. `Ok(false)`: cancelled, or no file was chosen. (Copies of a file are the same
/// file: one is written.)
pub fn print(
    job: &Job,
    sheets: &[Vec<Item>],
    fonts: &mut dyn pdf::Fonts,
    done: &(dyn Fn(usize) + Sync),
    cancelled: &(dyn Fn() -> bool + Sync),
) -> anyhow::Result<bool> {
    let Some(path) = &job.output else { return Ok(false) };
    let Some(data) = render(job, sheets, fonts, done, cancelled)? else { return Ok(false) };
    let file = std::path::Path::new(path);
    rp_core::paths::write_atomic(file, &data)
        .or_else(|e| match e.kind() {
            // (written over, an old PDF would be lost)
            std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => Err(e),
            // a folder that takes no new files, an old PDF that a viewer lets be written but not replaced
            _ => std::fs::write(file, &data),
        })
        .map_err(|e| anyhow::anyhow!("{path}: {e}"))?;
    Ok(true)
}
