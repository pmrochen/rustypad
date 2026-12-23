//! Printing on Linux: the CUPS printers and "Save to PDF" behind `rp_win::print`'s API.
//!
//! A printer's papers are kept from `capabilities` (the dialog asks for them first), so the
//! margins and the job find each paper's CUPS name and printable area without asking CUPS again.

use std::collections::HashMap;
use std::sync::Mutex;

use rp_core::print::{Face, Item, standard_papers};

use super::cups::{self, Info};
use super::fonts::{self, FontRef};
use super::pdf::{self, Doc};
use super::{Capabilities, Job, Paper, Printer, SAVE_TO_PDF};

/// Printer → what CUPS said about it.
static INFO: Mutex<Option<HashMap<String, Info>>> = Mutex::new(None);

fn info(printer: &str) -> Option<Info> {
    if let Some(i) = INFO.lock().ok()?.as_ref().and_then(|m| m.get(printer)).cloned() {
        return Some(i);
    }
    let i = cups::printer_info(printer)?;
    INFO.lock().ok()?.get_or_insert_with(HashMap::new).insert(printer.to_string(), i.clone());
    Some(i)
}

/// The paper the user's locale uses (`LC_PAPER`, as the desktop's own print dialogs read it).
fn regional_paper() -> u16 {
    let locale = ["LC_ALL", "LC_PAPER", "LANG"].iter().filter_map(|v| std::env::var(v).ok()).find(|v| !v.is_empty()).unwrap_or_default();
    // "en_US.UTF-8@euro" → "en_US"
    let locale = locale.split(['.', '@']).next().unwrap_or_default();
    rp_core::print::regional_paper(locale)
}

pub fn printers() -> Vec<Printer> {
    let mut list: Vec<Printer> = cups::printers().into_iter().map(|(name, default)| Printer { name, default, to_file: false }).collect();
    // (after the printers: the default printer stays the first choice; alone without CUPS)
    list.push(Printer { name: SAVE_TO_PDF.into(), default: false, to_file: true });
    list
}

pub fn capabilities(printer: &str) -> Option<Capabilities> {
    if printer == SAVE_TO_PDF {
        let papers = standard_papers();
        let regional = regional_paper();
        return Some(Capabilities {
            default_paper: if papers.iter().any(|p| p.id == regional) { regional } else { papers[0].id },
            papers,
            default_landscape: false,
            color: true,
            duplex: false,
            max_copies: 1,
        });
    }
    // (a fresh answer each time the dialog asks: the user may have changed the printer's options)
    if let Ok(mut m) = INFO.lock()
        && let Some(m) = m.as_mut()
    {
        m.remove(printer);
    }
    let i = info(printer)?;
    let papers: Vec<Paper> =
        i.media.iter().map(|m| Paper { id: m.id, name: m.label.clone(), width_mm: m.width_mm, height_mm: m.height_mm }).collect();
    let default_paper =
        i.default_media.or_else(|| papers.iter().find(|p| p.id == regional_paper()).map(|p| p.id)).or(papers.first().map(|p| p.id));
    Some(Capabilities {
        default_paper: default_paper.unwrap_or(0),
        papers,
        default_landscape: false,
        color: i.color,
        duplex: i.duplex,
        max_copies: 9999,
    })
}

pub fn min_margins(printer: &str, paper: u16, landscape: bool) -> Option<[f32; 4]> {
    if printer == SAVE_TO_PDF {
        return Some([0.0; 4]);
    }
    let i = info(printer)?;
    let m = i.media.iter().find(|m| m.id == paper)?.margins?;
    Some(if landscape { cups::landscape_margins(m, i.landscape_plus90) } else { m })
}

/// The document's fonts and their fallbacks, from fontconfig, each asked once.
#[derive(Default)]
struct System {
    asked: HashMap<(Face, char), Option<FontRef>>,
    emoji: Option<Option<FontRef>>,
}

impl pdf::Fonts for System {
    fn primary(&mut self, f: &Face) -> Option<FontRef> {
        fonts::find(&f.family, f.weight, f.italic)
    }

    fn fallback(&mut self, f: &Face, c: char) -> Option<FontRef> {
        self.asked.entry((f.clone(), c)).or_insert_with(|| fonts::fallback(&f.family, f.weight, f.italic, c)).clone()
    }

    fn emoji(&mut self) -> Option<FontRef> {
        self.emoji.get_or_insert_with(|| fonts::find("emoji", 400, false)).clone()
    }
}

/// The job's sheets as a PDF. `None`: cancelled.
fn render(
    job: &Job,
    sheets: &[Vec<Item>],
    done: &(dyn Fn(usize) + Sync),
    cancelled: &(dyn Fn() -> bool + Sync),
) -> anyhow::Result<Option<Vec<u8>>> {
    let doc = Doc { title: &job.title, sheet_mm: job.sheet_mm, color: job.color, faces: &job.fonts };
    pdf::write(&doc, sheets, &mut System::default(), done, cancelled)
}

pub fn print(
    job: &Job,
    sheets: &[Vec<Item>],
    done: &(dyn Fn(usize) + Sync),
    cancelled: &(dyn Fn() -> bool + Sync),
) -> anyhow::Result<bool> {
    // (Save to PDF without a file chosen: nothing to do)
    if job.printer == SAVE_TO_PDF && job.output.is_none() {
        return Ok(false);
    }
    let started = std::time::Instant::now();
    // (copies of a file are the same file: one is written)
    let data = render(job, sheets, done, cancelled)?;
    // (looked at once more: nothing has been written or sent so far)
    let Some(data) = data.filter(|_| !cancelled()) else { return Ok(false) };
    log::info!("print: {} sheets as a PDF of {} KB in {:?}", sheets.len(), data.len() / 1024, started.elapsed());
    if let Some(path) = &job.output {
        std::fs::write(path, data).map_err(|e| anyhow::anyhow!("{path}: {e}"))?;
        return Ok(true);
    }
    let i = info(&job.printer);
    let media = i.as_ref().and_then(|i| i.media.iter().find(|m| m.id == job.paper)).map(|m| m.key.clone());
    let options = cups::job_options(media.as_deref(), job.copies, job.duplex, job.color, i.as_ref());
    let file = temp_file(&data)?;
    let result = cups::submit(&job.printer, &job.title, &file, &options);
    let _ = std::fs::remove_file(&file);
    result.map(|()| true)
}

/// The PDF in a file of the user's own (only they can read it), for `lp`.
fn temp_file(data: &[u8]) -> anyhow::Result<std::path::PathBuf> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let dir = std::env::temp_dir();
    for n in 0..100u32 {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
        let path = dir.join(format!("rustypad-print-{}-{nanos}-{n}.pdf", std::process::id()));
        match std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path) {
            Ok(mut f) => {
                f.write_all(data)?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    anyhow::bail!("couldn't make a temporary file in {}", dir.display())
}
