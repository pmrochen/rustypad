//! The app's assets: its own logo plus the Lucide icons it uses (only those are embedded, on top
//! of gpui-kit's default component icons).

use std::borrow::Cow;

use gpui_kit::*;

/// The logo, as `svg().path(APP_ICON)`.
pub const APP_ICON: &str = "app/rustypad.svg";
const APP_ICON_SVG: &[u8] = include_bytes!("../assets/rustypad-small.svg");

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
        X
    ]
);

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == APP_ICON {
            return Ok(Some(Cow::Borrowed(APP_ICON_SVG)));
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
