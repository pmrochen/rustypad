//! The app's assets: its own logo and wordmark plus the Lucide icons it uses (only those are
//! embedded, on top of gpui-kit's default component icons).

use std::borrow::Cow;
use std::sync::LazyLock;

use gpui_kit::*;

/// The logo in the title bar's corner. Its asset path ends in the size to draw it at, in screen
/// pixels (`app_icon_path`).
const APP_ICON: &str = "app/rustypad.svg@";
const APP_ICON_SVG: &str = include_str!("../assets/rustypad-small.svg");

/// The logo drawn `pixels` screen pixels tall, as `img(app_icon_path(n))` in a box of that size.
/// GPUI draws an SVG image once, at twice its own size (2048 pixels for this file), and the
/// graphics card then shrinks it to the box without averaging, which leaves the `</>` jagged. Drawn
/// at the size it is shown at, it is not scaled at all.
pub fn app_icon_path(pixels: u32) -> SharedString {
    format!("{APP_ICON}{pixels}").into()
}

fn app_icon_svg(path: &str) -> Option<String> {
    let pixels: u32 = path.strip_prefix(APP_ICON)?.parse().ok()?;
    Some(sized(APP_ICON_SVG, pixels as f32 / SMOOTH_SVG_SCALE_FACTOR))
}

/// The wordmark (the logo beside the name, made by tools/make-icon), as
/// `img(WORDMARK)` on a dark theme and `img(WORDMARK_ON_LIGHT)` on a light one, `WORDMARK_HEIGHT`
/// pixels tall. GPUI draws an SVG image at twice its own size, so each file is given that height
/// here: it stays sharp up to 200 % scaling.
pub const WORDMARK: &str = "app/rustypad-wordmark.svg";
pub const WORDMARK_ON_LIGHT: &str = "app/rustypad-wordmark-on-light.svg";
pub const WORDMARK_HEIGHT: f32 = 44.0;
static WORDMARK_SVG: LazyLock<String> = LazyLock::new(|| sized(include_str!("../assets/rustypad-wordmark.svg"), WORDMARK_HEIGHT));
static WORDMARK_ON_LIGHT_SVG: LazyLock<String> =
    LazyLock::new(|| sized(include_str!("../assets/rustypad-wordmark-on-light.svg"), WORDMARK_HEIGHT));

/// The wordmark's width over its height.
pub fn wordmark_aspect() -> f32 {
    aspect(include_str!("../assets/rustypad-wordmark.svg"))
}

/// The width of a picture over its height, from the view box ("left top width height") of its first element.
/// One without it counts as square.
fn aspect(svg: &str) -> f32 {
    let numbers = svg.split_once("viewBox=\"").and_then(|(_, rest)| rest.split_once('"')).map_or("", |(numbers, _)| numbers);
    let mut size = numbers.split_whitespace().skip(2).map(str::parse::<f32>);
    match (size.next(), size.next()) {
        (Some(Ok(width)), Some(Ok(height))) if height > 0. => width / height,
        _ => 1.,
    }
}

/// The SVG made `height` pixels tall, by attributes of its outermost element (these files have none).
fn sized(svg: &str, height: f32) -> String {
    let width = height * aspect(svg);
    let (before, element) = svg.split_once("<svg ").unwrap_or(("", svg));
    format!("{before}<svg width=\"{width:.1}\" height=\"{height}\" {element}")
}

gpui_kit::assets::icon_assets!(
    ExtraIcons,
    [
        ALargeSmall,
        ArrowDown,
        ArrowUp,
        CaseSensitive,
        Calculator,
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
        Brackets,
        ChevronDown,
        ChevronRight,
        ChevronUp,
        ChevronsUpDown,
        CircleCheck,
        Clock,
        Coffee,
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
        HardDrive,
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
        Superscript,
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
        OctagonAlert,
        // the Home page
        House,
        FilePlus
    ]
);

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match path {
            WORDMARK => return Ok(Some(Cow::Borrowed(WORDMARK_SVG.as_bytes()))),
            WORDMARK_ON_LIGHT => return Ok(Some(Cow::Borrowed(WORDMARK_ON_LIGHT_SVG.as_bytes()))),
            _ => {}
        }
        if let Some(svg) = app_icon_svg(path) {
            return Ok(Some(Cow::Owned(svg.into_bytes())));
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
    use super::{AppAssets, WORDMARK, WORDMARK_HEIGHT, WORDMARK_ON_LIGHT, app_icon_path, wordmark_aspect};
    use gpui_kit::AssetSource as _;

    #[test]
    fn the_app_icon_is_drawn_at_the_size_it_is_shown_at() {
        // GPUI draws an SVG at twice its own size: 27 screen pixels are a 13.5 px file
        for (pixels, size) in [(18, "9.0"), (27, "13.5"), (28, "14.0"), (36, "18.0")] {
            let bytes = AppAssets.load(&app_icon_path(pixels)).unwrap().expect("embedded");
            let svg = std::str::from_utf8(&bytes).unwrap();
            assert!(svg.contains(&format!("<svg width=\"{size}\" ")), "{pixels}: {}", &svg[..400]);
        }
    }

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
