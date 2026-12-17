//! Printers through CUPS, without linking libcups: its command-line tools list the printers
//! (`lpstat`), give each one's options with the user's own defaults (`lpoptions -l`) and take the
//! job (`lp`). A printer's PPD, which CUPS serves over HTTP (the file itself is readable by root
//! only), adds what the tools do not say: each paper's size and printable area, the papers' names
//! and whether the printer prints in colour. Without it, papers of known names still get their
//! sizes from a table here, and the margins their defaults.
//!
//! Papers are numbered as Windows numbers them (`DMPAPER_*`, which the print settings keep), and
//! a paper without such a number gets one made from its name, the same at every start.
//!
//! Everything here waits for CUPS: call it off the UI thread. Every command has a time limit, so a
//! CUPS server that does not answer cannot hold a print job for ever.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rp_core::print::{Duplex, MM_PER_PT};

/// A choice list of `lpoptions -l`: `Key/Text: a *b c` (the `*` marks the default).
#[derive(Debug, Clone, PartialEq)]
pub struct Opt {
    pub key: String,
    pub choices: Vec<String>,
    pub default: Option<String>,
}

/// What a PPD says about papers and colour.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ppd {
    /// Paper name → (width, height) in points.
    pub sizes: HashMap<String, (f32, f32)>,
    /// Paper name → printable area (left, bottom, right, top) in points.
    pub areas: HashMap<String, [f32; 4]>,
    /// Paper name → the name to show.
    pub labels: HashMap<String, String>,
    pub default_size: Option<String>,
    pub color_device: Option<bool>,
    /// `*LandscapeOrientation: Plus90`: a landscape page is turned counter-clockwise onto the
    /// paper (its top on the paper's left edge). `Minus90`, and a PPD that does not say (libppd's
    /// default), turn it clockwise.
    pub landscape_plus90: bool,
}

/// One of a printer's papers.
#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    pub id: u16,
    /// CUPS' name for it (`-o media=`).
    pub key: String,
    pub label: String,
    pub width_mm: f32,
    pub height_mm: f32,
    /// Top, right, bottom, left, in mm, when the PPD gives the printable area.
    pub margins: Option<[f32; 4]>,
}

/// A printer's papers and options as rustypad uses them.
#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    pub media: Vec<Media>,
    pub default_media: Option<u16>,
    pub color: bool,
    pub duplex: bool,
    /// The PPD's choices of ColorModel for black and white and for colour (for printers that
    /// ignore IPP's print-color-mode).
    pub gray_model: Option<String>,
    pub color_model: Option<String>,
    /// Which way CUPS' filters turn a landscape page onto the paper (the PPD's `Plus90`: true),
    /// when the PPD was read.
    pub landscape_plus90: Option<bool>,
}

/// How long a CUPS tool may take (a remote server that is down).
const TIMEOUT: Duration = Duration::from_secs(15);

/// Runs a CUPS tool in the C locale (its words are parsed) and returns what it printed, or what
/// it said went wrong.
fn run(cmd: &str, args: &[&str]) -> Result<String, String> {
    let mut child = Command::new(cmd)
        .args(args)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{cmd}: {e}"))?;
    // (read on threads: a long answer would fill the pipe and stop the tool)
    let mut out = child.stdout.take();
    let mut err = child.stderr.take();
    let out_t = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(o) = out.as_mut() {
            let _ = o.read_to_string(&mut s);
        }
        s
    });
    let err_t = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = err.as_mut() {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() > TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{cmd}: CUPS did not answer"));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => return Err(format!("{cmd}: {e}")),
        }
    };
    let out = out_t.join().unwrap_or_default();
    let err = err_t.join().unwrap_or_default();
    if status.success() {
        Ok(out)
    } else {
        let msg = err.trim().lines().last().unwrap_or("").trim().to_string();
        Err(if msg.is_empty() { format!("{cmd} failed ({status})") } else { msg })
    }
}

/// `lpstat -e`: one destination a line.
pub fn parse_destinations(out: &str) -> Vec<String> {
    out.lines().map(str::trim).filter(|l| !l.is_empty() && !l.contains(char::is_whitespace)).map(str::to_string).collect()
}

/// `lpstat -d`: "system default destination: NAME".
pub fn parse_default(out: &str) -> Option<String> {
    out.lines().find_map(|l| l.trim().strip_prefix("system default destination:")).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// `lpoptions -p NAME -l`.
pub fn parse_options(out: &str) -> Vec<Opt> {
    out.lines()
        .filter_map(|l| {
            let (head, rest) = l.split_once(':')?;
            let key = head.split('/').next()?.trim();
            if key.is_empty() {
                return None;
            }
            let mut default = None;
            let choices = rest
                .split_whitespace()
                .map(|c| match c.strip_prefix('*') {
                    Some(d) => {
                        default = Some(d.to_string());
                        d.to_string()
                    }
                    None => c.to_string(),
                })
                .collect();
            Some(Opt { key: key.to_string(), choices, default })
        })
        .collect()
}

/// The numbers in a PPD's quoted value ("18 36 577 806").
fn numbers(value: &str) -> Vec<f32> {
    value.trim().trim_matches('"').split_whitespace().filter_map(|n| n.parse().ok()).collect()
}

pub fn parse_ppd(text: &str) -> Ppd {
    let mut ppd = Ppd::default();
    for line in text.lines() {
        let Some(line) = line.strip_prefix('*') else { continue };
        let Some((head, value)) = line.split_once(':') else { continue };
        let value = value.trim();
        // "*Keyword Option/Translation: value"
        let (keyword, option) = match head.split_once(' ') {
            Some((k, o)) => (k, Some(o.trim())),
            None => (head, None),
        };
        let (name, label) = match option {
            Some(o) => match o.split_once('/') {
                Some((n, l)) => (n.trim(), Some(l.trim())),
                None => (o, None),
            },
            None => ("", None),
        };
        match keyword {
            "DefaultPageSize" => ppd.default_size = Some(value.to_string()),
            "ColorDevice" => ppd.color_device = Some(value.eq_ignore_ascii_case("true")),
            "LandscapeOrientation" => ppd.landscape_plus90 = value.trim_matches('"').eq_ignore_ascii_case("Plus90"),
            "PaperDimension" => {
                if let [w, h] = numbers(value)[..] {
                    ppd.sizes.insert(name.to_string(), (w, h));
                }
            }
            "ImageableArea" => {
                if let [l, b, r, t] = numbers(value)[..] {
                    ppd.areas.insert(name.to_string(), [l, b, r, t]);
                }
            }
            "PageSize" => {
                if let Some(label) = label.filter(|l| !l.is_empty()) {
                    ppd.labels.insert(name.to_string(), label.to_string());
                }
            }
            _ => {}
        }
    }
    ppd
}

/// Papers of known names: Windows' number, the size in mm, the name to show. The names are the
/// PPD specification's (Adobe's) and CUPS'.
const KNOWN: &[(&str, u16, f32, f32, &str)] = &[
    ("Letter", 1, 215.9, 279.4, "Letter"),
    ("Tabloid", 3, 279.4, 431.8, "Tabloid"),
    ("Ledger", 4, 431.8, 279.4, "Ledger"),
    ("Legal", 5, 215.9, 355.6, "Legal"),
    ("Statement", 6, 139.7, 215.9, "Statement"),
    ("Executive", 7, 184.15, 266.7, "Executive"),
    ("A3", 8, 297.0, 420.0, "A3"),
    ("A4", 9, 210.0, 297.0, "A4"),
    ("A5", 11, 148.0, 210.0, "A5"),
    ("B4", 12, 257.0, 364.0, "B4 (JIS)"),
    ("B5", 13, 182.0, 257.0, "B5 (JIS)"),
    ("Folio", 14, 215.9, 330.2, "Folio"),
    ("Quarto", 15, 215.0, 275.0, "Quarto"),
    ("10x14", 16, 254.0, 355.6, "10 × 14 in"),
    ("11x17", 17, 279.4, 431.8, "11 × 17 in"),
    ("Env9", 19, 98.4, 225.4, "Envelope #9"),
    ("Env10", 20, 104.8, 241.3, "Envelope #10"),
    ("Env11", 21, 114.3, 263.5, "Envelope #11"),
    ("Env12", 22, 120.7, 279.4, "Envelope #12"),
    ("Env14", 23, 127.0, 292.1, "Envelope #14"),
    ("EnvDL", 27, 110.0, 220.0, "Envelope DL"),
    ("EnvC5", 28, 162.0, 229.0, "Envelope C5"),
    ("EnvC3", 29, 324.0, 458.0, "Envelope C3"),
    ("EnvC4", 30, 229.0, 324.0, "Envelope C4"),
    ("EnvC6", 31, 114.0, 162.0, "Envelope C6"),
    ("EnvC65", 32, 114.0, 229.0, "Envelope C6/C5"),
    ("EnvISOB4", 33, 250.0, 353.0, "Envelope B4"),
    ("EnvISOB5", 34, 176.0, 250.0, "Envelope B5"),
    ("EnvISOB6", 35, 176.0, 125.0, "Envelope B6"),
    ("EnvItalian", 36, 110.0, 230.0, "Envelope Italy"),
    ("EnvMonarch", 37, 98.4, 190.5, "Envelope Monarch"),
    ("EnvPersonal", 38, 92.1, 165.1, "Envelope 6¾"),
    ("ISOB4", 42, 250.0, 353.0, "B4 (ISO)"),
    ("Postcard", 43, 100.0, 148.0, "Japanese Postcard"),
    ("A2", 66, 420.0, 594.0, "A2"),
    ("A6", 70, 105.0, 148.0, "A6"),
    ("B6", 88, 128.0, 182.0, "B6 (JIS)"),
    ("A0", 0, 841.0, 1189.0, "A0"),
    ("A1", 0, 594.0, 841.0, "A1"),
    ("ISOB5", 0, 176.0, 250.0, "B5 (ISO)"),
    ("ISOB3", 0, 353.0, 500.0, "B3 (ISO)"),
    ("JISB4", 12, 257.0, 364.0, "B4 (JIS)"),
    ("JISB5", 13, 182.0, 257.0, "B5 (JIS)"),
    ("4x6", 0, 101.6, 152.4, "4 × 6 in"),
    ("5x7", 0, 127.0, 177.8, "5 × 7 in"),
    ("8x10", 0, 203.2, 254.0, "8 × 10 in"),
];

/// A number for a paper Windows has none for: made from its name, the same every time, in a
/// range Windows' own numbers do not reach.
fn made_id(name: &str) -> u16 {
    let mut h: u32 = 2166136261;
    for b in name.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    0x8000 | (h as u16 & 0x7fff)
}

/// A size written in the name: `w288h432` (points), PWG's `…_4x6in` / `…_100x150mm`, `69x95mm`.
fn size_in_name(name: &str) -> Option<(f32, f32)> {
    if let Some(rest) = name.strip_prefix('w')
        && let Some((w, h)) = rest.split_once('h')
        && let (Ok(w), Ok(h)) = (w.parse::<f32>(), h.parse::<f32>())
    {
        return Some((w * MM_PER_PT, h * MM_PER_PT));
    }
    let last = name.rsplit('_').next()?;
    let (num, unit) = match last.strip_suffix("mm") {
        Some(n) => (n, 1.0),
        None => (last.strip_suffix("in")?, 25.4),
    };
    let (w, h) = num.split_once('x')?;
    Some((w.parse::<f32>().ok()? * unit, h.parse::<f32>().ok()? * unit))
}

/// The papers of `PageSize`'s choices, with sizes from the PPD, else from their names. Variants of
/// a paper that is listed too ("A4.Fullbleed", borderless) are left out, as the margins are
/// rustypad's own.
pub fn media(choices: &[String], ppd: &Ppd) -> Vec<Media> {
    let mut out: Vec<Media> = Vec::new();
    for name in choices {
        if name.starts_with("Custom.") {
            continue;
        }
        if let Some((base, _)) = name.split_once('.')
            && choices.iter().any(|c| c == base)
        {
            continue;
        }
        let known = KNOWN.iter().find(|k| k.0.eq_ignore_ascii_case(name));
        let size = ppd
            .sizes
            .get(name)
            .map(|&(w, h)| (w * MM_PER_PT, h * MM_PER_PT))
            .or_else(|| known.map(|k| (k.2, k.3)))
            .or_else(|| size_in_name(name));
        let Some((w, h)) = size.filter(|&(w, h)| w > 0. && h > 0.) else { continue };
        let label = ppd.labels.get(name).cloned().or_else(|| known.map(|k| k.4.to_string())).unwrap_or_else(|| name.clone());
        let mut id = known.map_or(0, |k| k.1);
        if id == 0 {
            id = made_id(name);
        }
        while out.iter().any(|m| m.id == id) {
            id = if id == u16::MAX { 0x8000 } else { id + 1 };
        }
        let margins = ppd.areas.get(name).map(|&[l, b, r, t]| {
            let (pw, ph) = ppd.sizes.get(name).copied().unwrap_or((w / MM_PER_PT, h / MM_PER_PT));
            [(ph - t) * MM_PER_PT, (pw - r) * MM_PER_PT, b * MM_PER_PT, l * MM_PER_PT].map(|v| v.max(0.))
        });
        out.push(Media { id, key: name.clone(), label, width_mm: w, height_mm: h, margins });
    }
    out
}

fn gray_like(choice: &str) -> bool {
    let c = choice.to_ascii_lowercase();
    ["gray", "grey", "mono", "black", "kgray", "bw"].iter().any(|g| c.contains(g)) || c == "k"
}

/// A printer's papers and options from `lpoptions -l` and its PPD (if CUPS served it).
pub fn info(opts: &[Opt], ppd: Option<&Ppd>) -> Info {
    let landscape_plus90 = ppd.map(|p| p.landscape_plus90);
    let empty = Ppd::default();
    let ppd = ppd.unwrap_or(&empty);
    let find = |k: &str| opts.iter().find(|o| o.key == k);
    let page = find("PageSize").or_else(|| find("media"));
    let media = page.map(|o| media(&o.choices, ppd)).unwrap_or_default();
    let default_key = page.and_then(|o| o.default.clone()).or_else(|| ppd.default_size.clone());
    let default_media = default_key.and_then(|k| {
        let base = k.split('.').next().unwrap_or(&k).to_string();
        media.iter().find(|m| m.key == k || m.key == base).map(|m| m.id)
    });
    let model = find("ColorModel");
    // the printer's default when it is of the kind, else the plainest of them ("Gray" before "FastGray")
    let pick = |gray: bool| {
        let o = model?;
        let fits = |c: &&String| gray_like(c) == gray;
        o.default.as_ref().filter(fits).or_else(|| o.choices.iter().filter(fits).min_by_key(|c| c.len())).cloned()
    };
    let (gray_model, color_model) = (pick(true), pick(false));
    let color = ppd.color_device.unwrap_or(match model {
        Some(_) => color_model.is_some(),
        None => true,
    });
    let duplex = opts.iter().any(|o| o.key.contains("Duplex") && o.choices.iter().any(|c| c.contains("Duplex") || c.contains("Tumble")));
    Info { media, default_media, color, duplex, gray_model, color_model, landscape_plus90 }
}

/// The printable area's margins (top, right, bottom, left) of a landscape page, from the paper's
/// as it lies in the printer (portrait). CUPS' pdftopdf turns a landscape page the way the PPD's
/// `*LandscapeOrientation` says (libcupsfilters 2.0, checked in the sandbox with both values):
/// counter-clockwise for `Plus90` (the page's top on the paper's left edge), clockwise otherwise.
/// Not knowing the way, each side keeps clear of both edges it could land on.
pub fn landscape_margins([t, r, b, l]: [f32; 4], plus90: Option<bool>) -> [f32; 4] {
    match plus90 {
        Some(true) => [l, t, r, b],
        Some(false) => [r, b, l, t],
        None => {
            let (tb, lr) = (l.max(r), t.max(b));
            [tb, lr, tb, lr]
        }
    }
}

// ------------------------------------------------------------ the CUPS server

/// Where CUPS listens: `CUPS_SERVER`, else client.conf's ServerName, else its local socket.
fn server() -> String {
    if let Ok(s) = std::env::var("CUPS_SERVER")
        && !s.trim().is_empty()
    {
        return s.trim().to_string();
    }
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let confs = [home.map(|h| h.join(".cups/client.conf")), Some("/etc/cups/client.conf".into())];
    for conf in confs.into_iter().flatten() {
        if let Ok(text) = std::fs::read_to_string(conf)
            && let Some(name) = text.lines().find_map(|l| l.trim().strip_prefix("ServerName")).map(str::trim)
            && !name.is_empty()
        {
            return name.to_string();
        }
    }
    ["/run/cups/cups.sock", "/var/run/cups/cups.sock"]
        .into_iter()
        .find(|p| std::path::Path::new(p).exists())
        .unwrap_or("localhost:631")
        .to_string()
}

/// A body sent with `Transfer-Encoding: chunked`.
fn dechunk(mut body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(eol) = body.windows(2).position(|w| w == b"\r\n") {
        let size = std::str::from_utf8(&body[..eol]).ok().and_then(|s| usize::from_str_radix(s.split(';').next()?.trim(), 16).ok());
        let Some(size) = size.filter(|&n| n > 0) else { break };
        let start = eol + 2;
        let Some(chunk) = body.get(start..start + size) else { break };
        out.extend_from_slice(chunk);
        body = body.get(start + size + 2..).unwrap_or_default();
    }
    out
}

/// An HTTP GET from the CUPS server (plain HTTP: a server that needs TLS gives nothing).
fn http_get(path: &str) -> Option<Vec<u8>> {
    let server = server();
    let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nAccept-Encoding: identity\r\n\r\n");
    let mut response = Vec::new();
    if server.starts_with('/') {
        let mut s = std::os::unix::net::UnixStream::connect(&server).ok()?;
        s.set_read_timeout(Some(TIMEOUT)).ok()?;
        s.write_all(request.as_bytes()).ok()?;
        s.read_to_end(&mut response).ok()?;
    } else {
        use std::net::ToSocketAddrs;
        let host = server.split('/').next()?;
        let addr = if host.contains(':') && !host.starts_with('[') { host.to_string() } else { format!("{host}:631") };
        let addr = addr.to_socket_addrs().ok()?.next()?;
        let mut s = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(5)).ok()?;
        s.set_read_timeout(Some(TIMEOUT)).ok()?;
        s.write_all(request.as_bytes()).ok()?;
        s.read_to_end(&mut response).ok()?;
    }
    let split = response.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&response[..split]).to_ascii_lowercase();
    if !head.lines().next()?.contains(" 200") {
        return None;
    }
    let body = &response[split + 4..];
    Some(if head.contains("transfer-encoding: chunked") { dechunk(body) } else { body.to_vec() })
}

/// A printer name in a URL path.
fn escape(name: &str) -> String {
    name.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// The printers, the default one first, then by name. Empty without CUPS (or its server).
pub fn printers() -> Vec<(String, bool)> {
    let names = match run("lpstat", &["-e"]) {
        Ok(out) => parse_destinations(&out),
        Err(e) => {
            log::info!("no CUPS printers: {e}");
            return Vec::new();
        }
    };
    let default = run("lpstat", &["-d"]).ok().as_deref().and_then(parse_default);
    let mut list: Vec<(String, bool)> = names.into_iter().map(|n| (n.clone(), default.as_deref() == Some(n.as_str()))).collect();
    list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    list
}

pub fn printer_info(name: &str) -> Option<Info> {
    let opts = parse_options(&run("lpoptions", &["-p", name, "-l"]).ok()?);
    // (lpoptions says nothing, and succeeds, for a printer that is gone)
    if opts.is_empty() {
        return None;
    }
    // (an instance, "Printer/draft", has its printer's PPD)
    let queue = name.split('/').next().unwrap_or(name);
    let ppd = http_get(&format!("/printers/{}.ppd", escape(queue))).map(|b| parse_ppd(&String::from_utf8_lossy(&b)));
    Some(info(&opts, ppd.as_ref()))
}

/// The options `lp` is given for a job.
pub fn job_options(media: Option<&str>, copies: u16, duplex: Duplex, color: bool, info: Option<&Info>) -> Vec<String> {
    let mut o = vec!["-n".to_string(), copies.max(1).to_string(), "-o".into(), "collate=true".into()];
    if let Some(m) = media {
        o.extend(["-o".into(), format!("media={m}")]);
    }
    let sides = match duplex {
        Duplex::Off => "one-sided",
        Duplex::Long => "two-sided-long-edge",
        Duplex::Short => "two-sided-short-edge",
    };
    o.extend(["-o".into(), format!("sides={sides}")]);
    o.extend(["-o".into(), format!("print-color-mode={}", if color { "color" } else { "monochrome" })]);
    let model = info.and_then(|i| if color { i.color_model.as_ref() } else { i.gray_model.as_ref() });
    if let Some(m) = model {
        o.extend(["-o".into(), format!("ColorModel={m}")]);
    }
    o
}

/// Sends the PDF to the printer; CUPS keeps its own copy, so the file can go once this returns.
pub fn submit(printer: &str, title: &str, file: &std::path::Path, options: &[String]) -> anyhow::Result<()> {
    let mut args: Vec<&str> = vec!["-d", printer, "-t", title];
    args.extend(options.iter().map(String::as_str));
    let path = file.to_string_lossy();
    args.extend(["--", &path]);
    let out = run("lp", &args).map_err(|e| anyhow::anyhow!(e))?;
    log::info!("printed: {}", out.trim());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LPOPTIONS_LASER: &str = include_str!("fixtures/lpoptions-laser.txt");
    const LPOPTIONS_EVERYWHERE: &str = include_str!("fixtures/lpoptions-everywhere.txt");
    const LPOPTIONS_POSTSCRIPT: &str = include_str!("fixtures/lpoptions-postscript.txt");
    const PPD_EVERYWHERE: &str = include_str!("fixtures/everywhere.ppd");

    #[test]
    fn destinations_and_default() {
        assert_eq!(parse_destinations("Laser\nPDF\nPostScript\n\n"), ["Laser", "PDF", "PostScript"]);
        assert_eq!(parse_default("system default destination: Laser\n").as_deref(), Some("Laser"));
        assert_eq!(parse_default("no system default destination\n"), None);
        // lpstat -e with CUPS down prints nothing on stdout
        assert!(parse_destinations("").is_empty());
    }

    #[test]
    fn options() {
        let o = parse_options(LPOPTIONS_LASER);
        let page = o.iter().find(|o| o.key == "PageSize").unwrap();
        assert_eq!(page.default.as_deref(), Some("Letter"));
        assert!(page.choices.contains(&"A4.Fullbleed".to_string()));
        let duplex = o.iter().find(|o| o.key == "Duplex").unwrap();
        assert_eq!(duplex.choices, ["None", "DuplexNoTumble", "DuplexTumble"]);
        // nothing marked: no default
        let o = parse_options(LPOPTIONS_POSTSCRIPT);
        assert_eq!(o.iter().find(|o| o.key == "PageSize").unwrap().default, None);
    }

    #[test]
    fn papers_without_a_ppd() {
        let i = info(&parse_options(LPOPTIONS_LASER), None);
        // the borderless variants are not listed twice
        assert!(i.media.iter().all(|m| !m.key.contains('.')));
        let a4 = i.media.iter().find(|m| m.key == "A4").unwrap();
        assert_eq!((a4.id, a4.width_mm, a4.height_mm, a4.margins), (9, 210., 297., None));
        assert_eq!(i.default_media, Some(1));
        let odd = i.media.iter().find(|m| m.key == "69x95mm").unwrap();
        assert!(odd.id >= 0x8000 && (odd.width_mm - 69.).abs() < 0.01);
        assert!(i.duplex && i.color);
        assert_eq!(made_id("69x95mm"), made_id("69x95mm"));
    }

    #[test]
    fn papers_and_margins_from_the_ppd() {
        let ppd = parse_ppd(PPD_EVERYWHERE);
        assert_eq!(ppd.color_device, Some(false));
        assert_eq!(ppd.default_size.as_deref(), Some("Letter"));
        let i = info(&parse_options(LPOPTIONS_EVERYWHERE), Some(&ppd));
        assert!(!i.color && i.duplex);
        assert_eq!(i.gray_model.as_deref(), Some("Gray"));
        assert_eq!(i.color_model, None);
        let letter = i.media.iter().find(|m| m.key == "Letter").unwrap();
        // 18 pt all round
        for m in letter.margins.unwrap() {
            assert!((m - 6.35).abs() < 0.01, "{m}");
        }
        let a4 = i.media.iter().find(|m| m.key == "A4").unwrap();
        assert!((a4.width_mm - 210.).abs() < 0.01 && (a4.height_mm - 297.).abs() < 0.01);
        let env = i.media.iter().find(|m| m.key == "Env10").unwrap();
        assert_eq!(env.label, "Envelope #10");
    }

    #[test]
    fn landscape_turns_the_margins() {
        // top 1, right 2, bottom 3, left 4 on the paper
        let m = [1.0, 2.0, 3.0, 4.0];
        // Plus90: the page's top on the paper's left edge, its left on the paper's bottom
        assert_eq!(landscape_margins(m, Some(true)), [4.0, 1.0, 2.0, 3.0]);
        // Minus90: the page's top on the paper's right edge
        assert_eq!(landscape_margins(m, Some(false)), [2.0, 3.0, 4.0, 1.0]);
        assert_eq!(landscape_margins(m, None), [4.0, 3.0, 4.0, 3.0]);
        // the HP PPD says Plus90; the driverless one says nothing, which is Minus90
        assert!(parse_ppd("*LandscapeOrientation: Plus90\n").landscape_plus90);
        assert!(!parse_ppd(PPD_EVERYWHERE).landscape_plus90);
        assert_eq!(info(&parse_options(LPOPTIONS_LASER), None).landscape_plus90, None);
    }

    #[test]
    fn sizes_in_names() {
        assert_eq!(size_in_name("w288h432").map(|(w, h)| (w.round(), h.round())), Some((102., 152.)));
        assert_eq!(size_in_name("om_small-photo_100x150mm"), Some((100., 150.)));
        assert_eq!(size_in_name("na_index-4x6_4x6in"), Some((101.6, 152.4)));
        assert_eq!(size_in_name("Letter"), None);
    }

    #[test]
    fn lp_options() {
        let i = info(&parse_options(LPOPTIONS_EVERYWHERE), Some(&parse_ppd(PPD_EVERYWHERE)));
        let o = job_options(Some("A4"), 2, Duplex::Long, false, Some(&i)).join(" ");
        assert_eq!(o, "-n 2 -o collate=true -o media=A4 -o sides=two-sided-long-edge -o print-color-mode=monochrome -o ColorModel=Gray");
    }

    #[test]
    fn chunked_bodies() {
        assert_eq!(dechunk(b"4\r\nWiki\r\n5\r\npedia\r\n0\r\n\r\n"), b"Wikipedia");
        assert_eq!(escape("HP Laser/draft"), "HP%20Laser%2Fdraft");
    }
}
