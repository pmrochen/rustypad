//! The sizes of the menus and the menu bar, in two sets: `LARGE`, rustyfiles' (its fluent_menu.rs
//! and liquid.rs, the regular size), and `COMPACT`, close to Obsidian's menus, for the setting
//! Appearance › Compact menus. Every size the menu bar, its toolbar buttons, the menus' rows and
//! panels (main menus, the editor's right-click menu, the status bar's lists, the tab's menu) are
//! drawn with is here, side by side, so that one look can be adjusted without touching the code
//! that draws it. All values are pixels at 100 % scale.

use gpui_kit::App;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuMetrics {
    // ------------------------------------------------------------ the menu bar
    /// The bar under the tabs (File, Edit, View and the buttons after them).
    pub bar_h: f32,
    /// The bar with Appearance › Compact tab strip on.
    pub bar_h_compact_window: f32,
    /// A toolbar button (Cut, Copy, Paste, Undo, Redo, Settings).
    pub tool_w: f32,
    pub tool_h: f32,
    pub tool_icon: f32,
    /// The line between the menus and the toolbar buttons.
    pub tool_divider_h: f32,

    // ------------------------------------------------------------ a menu's panel
    /// A level's width. The editor's menu takes the width of its buttons on top instead (wider
    /// only when a row's text needs it, up to this), or more for the names of large buttons (see
    /// `ctx_menu`).
    pub menu_w: f32,
    /// Between the panel's edge and its rows: left, right and bottom.
    pub pad: f32,
    /// Between the panel's top edge and its first row, in a menu without buttons on top (the menu
    /// bar's menus, the status bar's lists, submenus).
    pub pad_top: f32,
    /// The panel's corners. Drawn as they are in the window (Linux); a popup level on Windows gets
    /// the nearest Windows has: under 2 square, under 6 small (about 4 px), else normal (about 8 px).
    pub panel_radius: f32,

    // ------------------------------------------------------------ a row
    /// A row's height.
    pub row_h: f32,
    /// The gap between two rows, each with its own highlight (none: the rows touch). Not next to a
    /// separator or a heading, which have room of their own.
    pub row_spacing: f32,
    /// From the row's edge to its icon, and from its shortcut or arrow to the other edge.
    pub row_pad_x: f32,
    /// Between the parts of a row: the icon, the label, the shortcut, the submenu's arrow.
    pub row_gap: f32,
    pub row_radius: f32,
    /// The icon, and the tick of an item that is on (the column is as wide, with or without one).
    pub row_icon: f32,
    /// The arrow of an item that opens a submenu.
    pub chevron: f32,
    /// The label's text.
    pub label_text: f32,
    /// The shortcut's or note's text, and a section heading's.
    pub hint_text: f32,

    // ------------------------------------------------------------ separators and headings
    /// The room above and below a separator's 1 px line (and under the buttons on top of the
    /// editor's menu, which end with such a line).
    pub sep_space: f32,
    /// A section heading (Language, Encoding): lower than a row, it only names the rows under it.
    pub heading_h: f32,
    /// The room above a heading's text.
    pub heading_pt: f32,

    // ------------------------------------------------------------ the editor menu's buttons on top
    // (the small icon-only look; Large icon buttons in the context menu has sizes of its own,
    // `NAMED_BUTTONS`, and is off while the menus are compact)
    /// From the panel's top edge to the buttons.
    pub quick_top: f32,
    /// From the buttons to the line under them (a separator's room follows the line).
    pub quick_bottom: f32,
    pub quick_button_w: f32,
    pub quick_button_h: f32,
    pub quick_icon: f32,
    /// Between the buttons.
    pub quick_gap: f32,
    /// From the panel's padding to the first button.
    pub quick_inset: f32,
}

impl MenuMetrics {
    /// rustyfiles' menus: the default on Windows.
    pub const LARGE: Self = Self {
        bar_h: 44.,
        bar_h_compact_window: 38.,
        tool_w: 36.,
        tool_h: 32.,
        tool_icon: 16.,
        tool_divider_h: 20.,

        menu_w: 300.,
        pad: 4.,
        pad_top: 5.,
        panel_radius: 8.,

        row_h: 32.,
        row_spacing: 0.,
        row_pad_x: 12.,
        row_gap: 12.,
        row_radius: 4.,
        row_icon: 16.,
        chevron: 12.,
        label_text: 14.,
        hint_text: 12.,

        sep_space: 4.,
        heading_h: 26.,
        heading_pt: 4.,

        quick_top: 9.,
        quick_bottom: 8.,
        quick_button_w: 36.,
        quick_button_h: 32.,
        quick_icon: 16.,
        quick_gap: 4.,
        quick_inset: 4.,
    };

    /// Compact menus (close to Obsidian's: 25 px rows, 8 px padding and gaps, 6 px around the
    /// rows and the separators' lines, radius 4 and 8): the default elsewhere than Windows.
    pub const COMPACT: Self = Self {
        // (the same whether the window is compact or not)
        bar_h: 32.,
        bar_h_compact_window: 32.,
        tool_w: 28.,
        tool_h: 26.,
        tool_icon: 16.,
        tool_divider_h: 16.,

        menu_w: 300.,
        pad: 6.,
        pad_top: 7.,
        panel_radius: 8.,

        row_h: 26.,
        row_spacing: 0.,
        row_pad_x: 8.,
        row_gap: 8.,
        row_radius: 4.,
        row_icon: 16.,
        chevron: 12.,
        label_text: 14.,
        hint_text: 12.,

        sep_space: 6.,
        heading_h: 22.,
        heading_pt: 4.,

        // (the toolbar's buttons)
        quick_top: 9.,
        quick_bottom: 6.,
        quick_button_w: 28.,
        quick_button_h: 26.,
        quick_icon: 16.,
        quick_gap: 4.,
        quick_inset: 0.,
    };

    /// The sizes the setting asks for now.
    pub fn get(cx: &App) -> Self {
        Self::for_setting(crate::settings::get(cx).compact_menus)
    }

    pub fn for_setting(compact: bool) -> Self {
        if compact { Self::COMPACT } else { Self::LARGE }
    }

    /// The menu bar's height, with or without Compact tab strip.
    pub fn bar_h(&self, compact_window: bool) -> f32 {
        if compact_window { self.bar_h_compact_window } else { self.bar_h }
    }

    /// A separator: its line and the room above and below it.
    pub fn sep_h(&self) -> f32 {
        2. * self.sep_space + 1.
    }
}

/// The buttons on top of the editor's menu with their names under their icons (Appearance › Large
/// icon buttons in the context menu; only with the large menus). They share the menu's width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NamedButtons {
    /// From the panel's top edge to the buttons.
    pub top: f32,
    /// From the buttons to the line under them.
    pub bottom: f32,
    pub button_h: f32,
    /// Between the buttons.
    pub gap: f32,
}

pub const NAMED_BUTTONS: NamedButtons = NamedButtons { top: 6.5, bottom: 5.5, button_h: 54., gap: 2. };

#[cfg(test)]
mod tests {
    use super::MenuMetrics;

    #[test]
    fn compact_is_never_larger() {
        let (l, c) = (MenuMetrics::LARGE, MenuMetrics::COMPACT);
        assert!(c.bar_h <= l.bar_h && c.bar_h_compact_window <= l.bar_h_compact_window);
        assert!(c.row_h <= l.row_h && c.tool_w <= l.tool_w && c.tool_h <= l.tool_h);
        assert!(c.quick_button_w <= l.quick_button_w && c.quick_button_h <= l.quick_button_h);
        // (the buttons and rows fit what holds them)
        for m in [l, c] {
            assert!(m.tool_h <= m.bar_h_compact_window.min(m.bar_h));
            assert!(m.pad_top >= m.pad && m.quick_top >= m.pad);
            assert!(m.heading_h <= m.row_h);
            assert!(m.row_icon + 2. * m.row_pad_x < m.menu_w);
        }
        assert_eq!(c.sep_h(), 13.);
        assert_eq!(l.sep_h(), 9.);
    }
}
