//! The app's assets: its own logo and wordmark plus the Lucide icons it uses (only those are
//! embedded, on top of gpui-kit's default component icons).

use std::borrow::Cow;
use std::sync::LazyLock;

use gpui_kit::*;

/// The logo, as `svg().path(APP_ICON)`.
pub const APP_ICON: &str = "app/rustypad.svg";
const APP_ICON_SVG: &[u8] = include_bytes!("../assets/rustypad-small.svg");

/// The wordmark (the logo beside the name, made by tools/make-icon as rustyfiles' is), as
/// `img(WORDMARK)` on a dark theme and `img(WORDMARK_ON_LIGHT)` on a light one, `WORDMARK_HEIGHT`
/// pixels tall. GPUI draws an SVG image at twice its own size, so each file is given that height
/// here: it stays sharp up to 200 % scaling, as rustyfiles' About page draws its own.
pub const WORDMARK: &str = "app/rustypad-wordmark.svg";
pub const WORDMARK_ON_LIGHT: &str = "app/rustypad-wordmark-on-light.svg";
pub const WORDMARK_HEIGHT: f32 = 44.0;
static WORDMARK_SVG: LazyLock<String> = LazyLock::new(|| sized(include_str!("../assets/rustypad-wordmark.svg"), WORDMARK_HEIGHT));
static WORDMARK_ON_LIGHT_SVG: LazyLock<String> =
    LazyLock::new(|| sized(include_str!("../assets/rustypad-wordmark-on-light.svg"), WORDMARK_HEIGHT));

/// The wordmark's width over its height.
pub fn wordmark_aspect() -> f32 {
    view_box(include_str!("../assets/rustypad-wordmark.svg")).map(|(w, h)| w / h).unwrap_or(3.3)
}

/// The width and height of an SVG's (first) view box.
fn view_box(svg: &str) -> Option<(f32, f32)> {
    let start = svg.find("viewBox=\"")? + 9;
    let end = start + svg[start..].find('"')?;
    let v: Vec<f32> = svg[start..end].split_whitespace().filter_map(|s| s.parse().ok()).collect();
    (v.len() == 4).then(|| (v[2], v[3]))
}

/// The SVG with its own size set to `height` (the width following its view box).
fn sized(svg: &str, height: f32) -> String {
    let width = view_box(svg).map(|(w, h)| height * w / h).unwrap_or(height);
    svg.replacen("<svg ", &format!("<svg width=\"{width:.1}\" height=\"{height}\" "), 1)
}

gpui_kit::assets::icon_assets!(
    ExtraIcons,
    [
        ALargeSmall,
        ArrowDown,
        ArrowUp,
        CaseSensitive,
        Regex,
        ReplaceAll,
        WholeWord,
        Activity,
        AppWindow,
        ArrowDownToLine,
        Binary,
        Bold,
        BookOpen,
        Braces,
        ChevronDown,
        ChevronRight,
        ChevronUp,
        ChevronsUpDown,
        CircleCheck,
        Clock,
        CornerDownLeft,
        CornerDownRight,
        Download,
        Eraser,
        Eye,
        FileCode,
        FileCog,
        FilePen,
        FileText,
        FoldVertical,
        FolderOpen,
        Gauge,
        GitCompare,
        Highlighter,
        ListIndentIncrease,
        Info,
        Keyboard,
        Languages,
        Layers,
        Library,
        ListOrdered,
        Map,
        Menu,
        MessageSquare,
        Minimize2,
        MouseRight,
        Palette,
        PanelBottom,
        Pilcrow,
        Plus,
        Power,
        RectangleHorizontal,
        RefreshCw,
        Replace,
        RotateCcw,
        Save,
        ScanText,
        ScrollText,
        Search,
        Settings,
        Sheet,
        Space,
        SpellCheck,
        Sparkles,
        SquareArrowOutUpRight,
        SquarePen,
        SquarePlus,
        Star,
        SunMoon,
        TextQuote,
        Quote,
        Timer,
        Type,
        Upload,
        TextWrap,
        UnfoldVertical,
        WandSparkles,
        Wrench,
        ArrowDownAZ,
        ArrowDownUp,
        ArrowDownZA,
        ArrowRightToLine,
        CalendarClock,
        CaseLower,
        CaseUpper,
        ClipboardPaste,
        Command,
        CopyPlus,
        FoldHorizontal,
        FolderSearch,
        Link,
        ListX,
        LogOut,
        Merge,
        MessageSquareCode,
        Rows3,
        SaveAll,
        Scan,
        Scissors,
        SquareDashedMousePointer,
        SquareX,
        TextCursorInput,
        Trash,
        UnfoldVertical,
        ZoomIn,
        ZoomOut,
        PanelTop,
        BookPlus,
        EyeOff,
        ChevronLeft,
        CopyX,
        PanelRightClose,
        ArchiveRestore,
        // the print dialog
        Printer,
        RectangleVertical,
        ChevronsLeft,
        ChevronsRight,
        Check,
        Minus,
        X,
        // the Markdown preview's alerts
        Lightbulb,
        MessageSquareWarning,
        TriangleAlert,
        OctagonAlert
    ]
);

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match path {
            APP_ICON => return Ok(Some(Cow::Borrowed(APP_ICON_SVG))),
            WORDMARK => return Ok(Some(Cow::Borrowed(WORDMARK_SVG.as_bytes()))),
            WORDMARK_ON_LIGHT => return Ok(Some(Cow::Borrowed(WORDMARK_ON_LIGHT_SVG.as_bytes()))),
            _ => {}
        }
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    // (not `super::*`: GPUI's own `test` macro would come with it)
    use super::{AppAssets, WORDMARK, WORDMARK_HEIGHT, WORDMARK_ON_LIGHT, wordmark_aspect};
    use gpui_kit::AssetSource as _;

    #[test]
    fn the_wordmark_is_served_at_its_height() {
        let aspect = wordmark_aspect();
        assert!((2.5..4.5).contains(&aspect), "{aspect}");
        for (path, ink) in [(WORDMARK, "#f2f0ec"), (WORDMARK_ON_LIGHT, "#1b1a1f")] {
            let bytes = AppAssets.load(path).unwrap().expect("embedded");
            let svg = std::str::from_utf8(&bytes).unwrap();
            let outer = &svg[svg.find("<svg ").unwrap()..];
            let outer = &outer[..outer.find('>').unwrap()];
            assert!(outer.contains(&format!("height=\"{WORDMARK_HEIGHT}\"")), "{outer}");
            assert!(outer.contains(&format!("width=\"{:.1}\"", WORDMARK_HEIGHT * aspect)), "{outer}");
            assert!(svg.contains(ink) && svg.contains("#ff6a1a"), "{path}: the name's two colours");
        }
    }
}
