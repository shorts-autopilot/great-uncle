//! The desktop's user-defined area.
//!
//! A screen is a 12 × 8 snap grid. Windows are placed, moved and resized by
//! grid cells and may never overlap. This module is headless: it knows nothing
//! about egui, the engine or show state, so placement can be tested without a
//! display.

/// Grid columns in the user-defined area.
pub const COLUMNS: u16 = 12;
/// Grid rows in the user-defined area.
pub const ROWS: u16 = 8;

/// Stable identity for one window on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowId(pub u64);

/// A rectangle in grid cells. The origin is the upper-left cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridRect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

impl GridRect {
    pub const fn new(x: u16, y: u16, width: u16, height: u16) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(self) -> u16 {
        self.x.saturating_add(self.width)
    }

    pub fn bottom(self) -> u16 {
        self.y.saturating_add(self.height)
    }

    fn overlaps(self, other: GridRect) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }
}

/// The window types that can be filled from the current snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WindowKind {
    ThreeD,
    Beam,
    Color,
    CommandLine,
    CommandLineHistory,
    Control,
    Dimmer,
    DmxSheet,
    Dynamic,
    Effects,
    EncoderBar,
    Filters,
    FixtureSheet,
    Focus,
    Gobo,
    Groups,
    Masters,
    Patch,
    Playbacks,
    Pools,
    Position,
    Presets,
    RunningPlaybacks,
    SequenceSheet,
    Shapers,
    Status,
    Timecode,
    Worlds,
}

impl WindowKind {
    /// Alphabetical, like the manual's All tab.
    pub const ALL: [WindowKind; 28] = [
        WindowKind::ThreeD,
        WindowKind::Beam,
        WindowKind::Color,
        WindowKind::CommandLine,
        WindowKind::CommandLineHistory,
        WindowKind::Control,
        WindowKind::DmxSheet,
        WindowKind::Dimmer,
        WindowKind::Dynamic,
        WindowKind::Effects,
        WindowKind::EncoderBar,
        WindowKind::Filters,
        WindowKind::FixtureSheet,
        WindowKind::Focus,
        WindowKind::Gobo,
        WindowKind::Groups,
        WindowKind::Masters,
        WindowKind::Patch,
        WindowKind::Playbacks,
        WindowKind::Pools,
        WindowKind::Position,
        WindowKind::Presets,
        WindowKind::RunningPlaybacks,
        WindowKind::SequenceSheet,
        WindowKind::Shapers,
        WindowKind::Status,
        WindowKind::Timecode,
        WindowKind::Worlds,
    ];

    pub fn title(self) -> &'static str {
        match self {
            WindowKind::ThreeD => "3D Viewer",
            WindowKind::Beam => "Beam",
            WindowKind::Color => "Color",
            WindowKind::CommandLine => "Command Line",
            WindowKind::CommandLineHistory => "Command Line History",
            WindowKind::Control => "Control",
            WindowKind::Dimmer => "Dimmer",
            WindowKind::DmxSheet => "DMX Sheet",
            WindowKind::Dynamic => "Dynamic",
            WindowKind::Effects => "Effects",
            WindowKind::EncoderBar => "Encoder Bar",
            WindowKind::Filters => "Filters",
            WindowKind::FixtureSheet => "Fixture Sheet",
            WindowKind::Focus => "Focus",
            WindowKind::Gobo => "Gobo",
            WindowKind::Groups => "Groups",
            WindowKind::Masters => "Masters",
            WindowKind::Patch => "Patch",
            WindowKind::Playbacks => "Playbacks",
            WindowKind::Pools => "Pools",
            WindowKind::Position => "Position",
            WindowKind::Presets => "Presets",
            WindowKind::RunningPlaybacks => "Running Playbacks",
            WindowKind::SequenceSheet => "Sequence Sheet",
            WindowKind::Shapers => "Shapers",
            WindowKind::Status => "Status",
            WindowKind::Timecode => "Timecode Viewer",
            WindowKind::Worlds => "Worlds",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            WindowKind::ThreeD => "The rig on a lit stage, seen from any angle",
            WindowKind::Beam => "The Beam preset pool",
            WindowKind::Color => "The Color preset pool",
            WindowKind::CommandLine => "A prompt and the last result",
            WindowKind::CommandLineHistory => "Commands and their results",
            WindowKind::Control => "The Control preset pool",
            WindowKind::Dimmer => "The Dimmer preset pool",
            WindowKind::DmxSheet => "Rendered DMX slot values",
            WindowKind::Dynamic => "The preset pool of the selected Encoder Bar tab",
            WindowKind::Effects => "Stored effects and their run state",
            WindowKind::EncoderBar => "Four encoder wheels for the selected fixtures",
            WindowKind::Filters => "Stored attribute filters",
            WindowKind::FixtureSheet => "Every fixture's current parameter values",
            WindowKind::Focus => "The Focus preset pool",
            WindowKind::Gobo => "The Gobo preset pool",
            WindowKind::Groups => "Stored fixture groups",
            WindowKind::Masters => "Grand, rate, tempo and page",
            WindowKind::Patch => "Fixture numbers, types, modes and addresses",
            WindowKind::Playbacks => "Nine executor faders and the grand master",
            WindowKind::Pools => "Sequences, presets, groups, worlds, filters and effects",
            WindowKind::Position => "The Position preset pool",
            WindowKind::Presets => "Presets with several value types in one pool",
            WindowKind::RunningPlaybacks => "Playbacks that are on stage",
            WindowKind::SequenceSheet => {
                "Cues in the active sequence: No, Name, Trig, Fade, Delay, MIB"
            }
            WindowKind::Shapers => "The Shapers preset pool",
            WindowKind::Status => "The same lines as the Status command",
            WindowKind::Timecode => "Timecode shows, tracks and markers",
            WindowKind::Worlds => "Stored worlds",
        }
    }

    /// Default placement size, in grid cells.
    pub fn default_size(self) -> (u16, u16) {
        match self {
            WindowKind::ThreeD => (8, 6),
            WindowKind::EncoderBar => (8, 3),
            WindowKind::FixtureSheet | WindowKind::SequenceSheet => (8, 5),
            WindowKind::Playbacks | WindowKind::Pools | WindowKind::Status => (5, 4),
            WindowKind::RunningPlaybacks => (5, 3),
            WindowKind::Timecode => (7, 4),
            WindowKind::CommandLineHistory | WindowKind::DmxSheet => (6, 4),
            WindowKind::CommandLine => (6, 2),
            WindowKind::Patch => (6, 3),
            WindowKind::Beam
            | WindowKind::Color
            | WindowKind::Control
            | WindowKind::Dimmer
            | WindowKind::Dynamic
            | WindowKind::Effects
            | WindowKind::Filters
            | WindowKind::Focus
            | WindowKind::Gobo
            | WindowKind::Groups
            | WindowKind::Masters
            | WindowKind::Position
            | WindowKind::Presets
            | WindowKind::Shapers
            | WindowKind::Worlds => (4, 3),
        }
    }

    /// The smallest useful size, in grid cells. Panes clip or scroll their
    /// content, so most shrink to two by two cells and the single-line command,
    /// status and single-pool grid windows to two by one (a pool window one
    /// cell tall becomes one endless row). The Fixture Sheet and Sequence Sheet
    /// keep four cells so their frozen columns leave a table column in view,
    /// and the Encoder Bar keeps four for its eight tabs.
    pub fn min_size(self) -> (u16, u16) {
        match self {
            WindowKind::FixtureSheet | WindowKind::EncoderBar | WindowKind::SequenceSheet => (4, 2),
            WindowKind::CommandLine
            | WindowKind::RunningPlaybacks
            | WindowKind::Status
            | WindowKind::Beam
            | WindowKind::Color
            | WindowKind::Control
            | WindowKind::Dimmer
            | WindowKind::Dynamic
            | WindowKind::Position
            | WindowKind::Presets
            | WindowKind::Groups
            | WindowKind::Worlds
            | WindowKind::Filters
            | WindowKind::Effects
            | WindowKind::Focus
            | WindowKind::Gobo
            | WindowKind::Shapers => (2, 1),
            WindowKind::ThreeD
            | WindowKind::Playbacks
            | WindowKind::Pools
            | WindowKind::Timecode
            | WindowKind::CommandLineHistory
            | WindowKind::DmxSheet
            | WindowKind::Masters
            | WindowKind::Patch => (2, 2),
        }
    }
}

/// Add Window picker tabs. `All` is the union; the others mirror the
/// grandMA3 categories this build can populate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowTab {
    Common,
    Pools,
    Presets,
    Playback,
    Tools,
    All,
}

impl WindowTab {
    pub const ALL: [WindowTab; 6] = [
        WindowTab::Common,
        WindowTab::Pools,
        WindowTab::Presets,
        WindowTab::Playback,
        WindowTab::Tools,
        WindowTab::All,
    ];

    pub fn title(self) -> &'static str {
        match self {
            WindowTab::Common => "Common",
            WindowTab::Pools => "Pools",
            WindowTab::Presets => "Presets",
            WindowTab::Playback => "Playback",
            WindowTab::Tools => "Tools",
            WindowTab::All => "All",
        }
    }

    pub fn kinds(self) -> &'static [WindowKind] {
        const COMMON: &[WindowKind] = &[
            WindowKind::ThreeD,
            WindowKind::EncoderBar,
            WindowKind::FixtureSheet,
            WindowKind::SequenceSheet,
            WindowKind::Playbacks,
            WindowKind::CommandLine,
            WindowKind::CommandLineHistory,
            WindowKind::DmxSheet,
        ];
        const POOLS: &[WindowKind] = &[
            WindowKind::Pools,
            WindowKind::Groups,
            WindowKind::Worlds,
            WindowKind::Filters,
            WindowKind::Effects,
            WindowKind::Timecode,
        ];
        const PRESETS: &[WindowKind] = &[
            WindowKind::Dimmer,
            WindowKind::Position,
            WindowKind::Gobo,
            WindowKind::Color,
            WindowKind::Beam,
            WindowKind::Focus,
            WindowKind::Control,
            WindowKind::Shapers,
            WindowKind::Presets,
            WindowKind::Dynamic,
        ];
        const PLAYBACK: &[WindowKind] = &[
            WindowKind::SequenceSheet,
            WindowKind::Playbacks,
            WindowKind::RunningPlaybacks,
            WindowKind::Masters,
        ];
        const TOOLS: &[WindowKind] = &[
            WindowKind::ThreeD,
            WindowKind::EncoderBar,
            WindowKind::Patch,
            WindowKind::Status,
            WindowKind::CommandLine,
            WindowKind::CommandLineHistory,
            WindowKind::DmxSheet,
        ];
        match self {
            WindowTab::Common => COMMON,
            WindowTab::Pools => POOLS,
            WindowTab::Presets => PRESETS,
            WindowTab::Playback => PLAYBACK,
            WindowTab::Tools => TOOLS,
            WindowTab::All => &WindowKind::ALL,
        }
    }
}

/// One placed window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub id: WindowId,
    pub kind: WindowKind,
    pub rect: GridRect,
}

/// The user-defined area. Empty until the operator adds a window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    windows: Vec<Window>,
    next_id: u64,
}

impl Default for Workspace {
    fn default() -> Self {
        Self::new()
    }
}

impl Workspace {
    /// A blank screen.
    pub fn new() -> Self {
        Self {
            windows: Vec::new(),
            next_id: 1,
        }
    }

    pub fn windows(&self) -> &[Window] {
        &self.windows
    }

    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    pub fn get(&self, id: WindowId) -> Option<&Window> {
        self.windows.iter().find(|window| window.id == id)
    }

    /// Add a window at the first free place. Returns `None` when the screen
    /// has no rectangle large enough.
    pub fn add(&mut self, kind: WindowKind) -> Option<WindowId> {
        self.add_at(kind, None)
    }

    /// Add a window, preferring `cell` when it can fit there. A window starts
    /// at its default size; when the screen has no room for that, it tries
    /// smaller sizes down to its minimum, largest area first, so a tight free
    /// area can still hold a window. With a clicked cell, the largest size
    /// that fits there wins even when the default would fit elsewhere.
    pub fn add_at(&mut self, kind: WindowKind, cell: Option<(u16, u16)>) -> Option<WindowId> {
        let (default_width, default_height) = kind.default_size();
        let (min_width, min_height) = kind.min_size();
        let default_width = default_width.min(COLUMNS).max(min_width.min(COLUMNS));
        let default_height = default_height.min(ROWS).max(min_height.min(ROWS));
        let mut sizes: Vec<(u16, u16)> = Vec::new();
        for width in min_width.min(default_width)..=default_width {
            for height in min_height.min(default_height)..=default_height {
                sizes.push((width, height));
            }
        }
        // Largest area first; wider first on a tie, then taller, then the
        // size loop's ascending order is reversed into a deterministic list.
        sizes.sort_by_key(|&(width, height)| {
            (
                std::cmp::Reverse(u32::from(width) * u32::from(height)),
                std::cmp::Reverse(width),
                std::cmp::Reverse(height),
            )
        });

        // The clicked cell is strongest: use the largest size that fits there.
        if let Some((click_x, click_y)) = cell {
            for &(width, height) in &sizes {
                let x = click_x.min(COLUMNS.saturating_sub(width));
                let y = click_y.min(ROWS.saturating_sub(height));
                let rect = GridRect::new(x, y, width, height);
                if self.fits(rect, None) {
                    return Some(self.place(kind, rect));
                }
            }
        }

        // Otherwise take the largest window that fits anywhere on the screen.
        for (width, height) in sizes {
            for y in 0..=ROWS.saturating_sub(height) {
                for x in 0..=COLUMNS.saturating_sub(width) {
                    let rect = GridRect::new(x, y, width, height);
                    if self.fits(rect, None) {
                        return Some(self.place(kind, rect));
                    }
                }
            }
        }
        None
    }

    fn place(&mut self, kind: WindowKind, rect: GridRect) -> WindowId {
        let id = WindowId(self.next_id);
        self.next_id += 1;
        self.windows.push(Window { id, kind, rect });
        id
    }

    /// Remove one window. The remaining windows keep their IDs and places.
    pub fn remove(&mut self, id: WindowId) -> bool {
        let before = self.windows.len();
        self.windows.retain(|window| window.id != id);
        self.windows.len() != before
    }

    /// Return to the blank screen.
    pub fn clear(&mut self) {
        self.windows.clear();
    }

    /// Move a window to a new cell. Returns false when the rectangle is off
    /// the screen or would overlap another window.
    pub fn move_to(&mut self, id: WindowId, x: u16, y: u16) -> bool {
        let Some(window) = self.windows.iter().find(|window| window.id == id).copied() else {
            return false;
        };
        let rect = GridRect::new(x, y, window.rect.width, window.rect.height);
        if !self.fits(rect, Some(id)) {
            return false;
        }
        if let Some(window) = self.windows.iter_mut().find(|window| window.id == id) {
            window.rect.x = x;
            window.rect.y = y;
            true
        } else {
            false
        }
    }

    /// Resize a window, clamping to the screen edge. Returns false when the
    /// result is below the kind's minimum or overlaps another window.
    pub fn resize(&mut self, id: WindowId, width: u16, height: u16) -> bool {
        let Some(window) = self.windows.iter().find(|window| window.id == id).copied() else {
            return false;
        };
        let (min_width, min_height) = window.kind.min_size();
        let width = width.min(COLUMNS.saturating_sub(window.rect.x));
        let height = height.min(ROWS.saturating_sub(window.rect.y));
        if width < min_width || height < min_height {
            return false;
        }
        let rect = GridRect::new(window.rect.x, window.rect.y, width, height);
        if !self.fits(rect, Some(id)) {
            return false;
        }
        if let Some(window) = self.windows.iter_mut().find(|window| window.id == id) {
            window.rect.width = width;
            window.rect.height = height;
            true
        } else {
            false
        }
    }

    /// The window containing a grid cell, if any.
    pub fn window_at(&self, x: u16, y: u16) -> Option<&Window> {
        self.windows.iter().find(|window| {
            x >= window.rect.x
                && x < window.rect.right()
                && y >= window.rect.y
                && y < window.rect.bottom()
        })
    }

    fn fits(&self, rect: GridRect, ignore: Option<WindowId>) -> bool {
        if rect.width == 0 || rect.height == 0 {
            return false;
        }
        if rect.right() > COLUMNS || rect.bottom() > ROWS {
            return false;
        }
        !self
            .windows
            .iter()
            .any(|window| Some(window.id) != ignore && rect.overlaps(window.rect))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_workspace_is_blank() {
        let workspace = Workspace::new();
        assert!(workspace.is_empty());
        assert!(workspace.windows().is_empty());
        assert_eq!(workspace, Workspace::default());
    }

    #[test]
    fn add_uses_the_first_free_slot_and_unique_ids() {
        let mut workspace = Workspace::new();
        let first = workspace.add(WindowKind::FixtureSheet).unwrap();
        let second = workspace.add(WindowKind::Groups).unwrap();
        assert_ne!(first, second);
        assert_eq!(workspace.windows().len(), 2);
        let first_rect = workspace.get(first).unwrap().rect;
        assert_eq!(first_rect, GridRect::new(0, 0, 8, 5));
        let second_rect = workspace.get(second).unwrap().rect;
        assert_eq!(second_rect, GridRect::new(8, 0, 4, 3));
        assert_eq!(workspace.window_at(0, 0).unwrap().id, first);
        assert!(workspace.window_at(11, 7).is_none());
    }

    #[test]
    fn add_at_prefers_the_clicked_cell_then_falls_back() {
        let mut workspace = Workspace::new();
        let id = workspace.add_at(WindowKind::Groups, Some((4, 3))).unwrap();
        assert_eq!(workspace.get(id).unwrap().rect, GridRect::new(4, 3, 4, 3));

        let second = workspace.add_at(WindowKind::Groups, Some((4, 3))).unwrap();
        assert_ne!(second, id);
        let rect = workspace.get(second).unwrap().rect;
        assert!(!rect.overlaps(workspace.get(id).unwrap().rect));
    }

    #[test]
    fn a_full_screen_refuses_more_windows() {
        let mut workspace = Workspace::new();
        let mut placed = 0;
        while workspace.add(WindowKind::Status).is_some() {
            placed += 1;
            assert!(placed < 100, "placement loop did not terminate");
        }
        assert!(placed > 0);
        assert!(workspace.add(WindowKind::Status).is_none());
    }

    #[test]
    fn move_and_resize_keep_windows_inside_and_apart() {
        let mut workspace = Workspace::new();
        let first = workspace.add(WindowKind::Groups).unwrap();
        let second = workspace.add(WindowKind::Groups).unwrap();
        assert!(!workspace.move_to(second, 0, 0), "overlap must be refused");
        assert!(workspace.move_to(second, 4, 3));
        assert!(!workspace.move_to(second, 11, 0), "outside must be refused");
        assert!(!workspace.resize(second, 0, 0), "minimum must be enforced");
        assert!(workspace.resize(second, 12, 3), "edge must clamp");
        assert_eq!(workspace.get(second).unwrap().rect.width, 8);
        assert!(workspace.resize(second, 4, 3));
        assert_eq!(
            workspace.get(second).unwrap().rect,
            GridRect::new(4, 3, 4, 3)
        );
        assert_eq!(
            workspace.get(first).unwrap().rect,
            GridRect::new(0, 0, 4, 3)
        );
    }

    #[test]
    fn resize_refuses_to_cover_a_neighbour() {
        let mut workspace = Workspace::new();
        let first = workspace.add(WindowKind::Groups).unwrap();
        workspace.add(WindowKind::Groups).unwrap();
        workspace.add(WindowKind::Groups).unwrap();
        let below = workspace.add(WindowKind::Groups).unwrap();
        assert_eq!(
            workspace.get(below).unwrap().rect,
            GridRect::new(0, 3, 4, 3)
        );
        assert!(!workspace.resize(first, 4, 8));
        assert_eq!(
            workspace.get(first).unwrap().rect,
            GridRect::new(0, 0, 4, 3)
        );
    }

    #[test]
    fn resize_clamps_to_the_edge_but_can_reduce_to_the_minimum() {
        let mut workspace = Workspace::new();
        let id = workspace
            .add_at(WindowKind::FixtureSheet, Some((6, 4)))
            .unwrap();
        assert!(workspace.resize(id, 99, 99));
        let rect = workspace.get(id).unwrap().rect;
        assert_eq!(rect.width, 8);
        assert_eq!(rect.height, 5);
        assert!(workspace.resize(id, 4, 2));
        assert!(!workspace.resize(id, 4, 1));
        assert!(!workspace.resize(id, 3, 2));
    }

    #[test]
    fn a_window_shrinks_to_fit_a_smaller_free_area_when_spawned() {
        let mut workspace = Workspace::new();
        for x in [0_u16, 6] {
            for y in [0_u16, 2, 4] {
                let id = workspace
                    .add_at(WindowKind::CommandLine, Some((x, y)))
                    .expect("a 6 × 2 command line fills its two rows");
                assert_eq!(workspace.get(id).unwrap().rect.width, 6);
                assert_eq!(workspace.get(id).unwrap().rect.height, 2);
            }
        }
        assert_eq!(workspace.windows().len(), 6, "rows 0..6 are full");

        // Only a 12 × 2 strip is free: the Fixture Sheet shrinks from 8 × 5
        // to fit the clicked strip instead of refusing to spawn.
        let sheet = workspace
            .add_at(WindowKind::FixtureSheet, Some((0, 6)))
            .expect("the sheet fits a 12 × 2 strip");
        assert_eq!(
            workspace.get(sheet).unwrap().rect,
            GridRect::new(0, 6, 8, 2)
        );

        // The remaining 4 × 2 corner holds the Encoder Bar at its new minimum.
        let bar = workspace
            .add_at(WindowKind::EncoderBar, Some((8, 6)))
            .expect("the encoder bar fits a 4 × 2 gap");
        assert_eq!(workspace.get(bar).unwrap().rect, GridRect::new(8, 6, 4, 2));
        assert!(
            workspace.add(WindowKind::Status).is_none(),
            "screen is full"
        );
    }

    #[test]
    fn an_occupied_clicked_cell_falls_back_to_the_largest_free_area() {
        let mut workspace = Workspace::new();
        // Fill the screen except the top-left 8 × 3 rectangle.
        workspace.add_at(WindowKind::Presets, Some((8, 0))).unwrap();
        for x in [0_u16, 4, 8] {
            workspace.add_at(WindowKind::Presets, Some((x, 3))).unwrap();
        }
        for x in [0_u16, 4, 8] {
            workspace.add_at(WindowKind::Presets, Some((x, 6))).unwrap();
        }
        // Clicking inside the occupied top-right cell cannot hold any size, so
        // the Encoder Bar takes its default 8 × 3 at the top-left instead.
        let bar = workspace
            .add_at(WindowKind::EncoderBar, Some((10, 1)))
            .expect("the free top-left area holds the bar");
        assert_eq!(workspace.get(bar).unwrap().rect, GridRect::new(0, 0, 8, 3));
        assert!(
            workspace.add(WindowKind::Status).is_none(),
            "screen is full"
        );
    }

    #[test]
    fn a_clicked_cell_wins_over_a_larger_free_area_elsewhere() {
        let mut workspace = Workspace::new();
        // Leave an 8 × 3 area at the top-left, fill rows 3..6, and leave a
        // 4 × 2 corner at the bottom-right around the click at (8, 6).
        workspace.add_at(WindowKind::Presets, Some((8, 0))).unwrap();
        for x in [0_u16, 4, 8] {
            workspace.add_at(WindowKind::Presets, Some((x, 3))).unwrap();
        }
        for x in [0_u16, 4] {
            let id = workspace
                .add_at(WindowKind::Presets, Some((x, 6)))
                .expect("the bottom-left cells shrink to 4 × 2");
            assert_eq!(workspace.get(id).unwrap().rect.height, 2);
        }

        // The default 8 × 3 Encoder Bar fits at the top-left, but the click at
        // the 4 × 2 corner wins with the largest size that fits there.
        let bar = workspace
            .add_at(WindowKind::EncoderBar, Some((8, 6)))
            .expect("the clicked corner holds a reduced encoder bar");
        let rect = workspace.get(bar).unwrap().rect;
        assert_eq!(rect, GridRect::new(8, 6, 4, 2));

        // Without a clicked cell, the next one takes the full 8 × 3 area.
        let second = workspace
            .add_at(WindowKind::EncoderBar, None)
            .expect("the top-left holds a default encoder bar");
        assert_eq!(
            workspace.get(second).unwrap().rect,
            GridRect::new(0, 0, 8, 3)
        );
    }

    #[test]
    fn remove_and_clear_keep_the_rest_of_the_screen() {
        let mut workspace = Workspace::new();
        let first = workspace.add(WindowKind::Groups).unwrap();
        let second = workspace.add(WindowKind::Pools).unwrap();
        assert!(workspace.remove(first));
        assert!(!workspace.remove(first));
        assert_eq!(workspace.windows().len(), 1);
        assert_eq!(workspace.windows()[0].id, second);
        workspace.clear();
        assert!(workspace.is_empty());
    }

    #[test]
    fn every_catalogue_tile_opens_its_window_at_the_clicked_cell() {
        for tab in WindowTab::ALL {
            for kind in tab.kinds() {
                let mut workspace = Workspace::new();
                let id = workspace.add_at(*kind, Some((3, 2))).unwrap();
                let window = workspace.get(id).unwrap();
                assert_eq!(window.kind, *kind, "{tab:?} tile {kind:?}");
                assert_eq!(
                    (window.rect.x, window.rect.y),
                    (3, 2),
                    "{tab:?} tile {kind:?} keeps the clicked cell"
                );
            }
        }
    }

    #[test]
    fn the_catalogue_has_twenty_eight_kinds_and_opens_with_the_3d_viewer() {
        assert_eq!(WindowKind::ALL.len(), 28);
        assert_eq!(WindowKind::ALL[0], WindowKind::ThreeD);
        assert_eq!(WindowKind::ThreeD.title(), "3D Viewer");
        assert_eq!(WindowKind::ThreeD.default_size(), (8, 6));
        assert_eq!(WindowKind::ThreeD.min_size(), (2, 2));
        assert!(WindowTab::Common.kinds().contains(&WindowKind::ThreeD));
        assert!(WindowTab::Tools.kinds().contains(&WindowKind::ThreeD));
    }

    #[test]
    fn the_presets_tab_holds_each_feature_pool_plus_presets_and_dynamic() {
        assert_eq!(
            WindowTab::Presets.kinds(),
            [
                WindowKind::Dimmer,
                WindowKind::Position,
                WindowKind::Gobo,
                WindowKind::Color,
                WindowKind::Beam,
                WindowKind::Focus,
                WindowKind::Control,
                WindowKind::Shapers,
                WindowKind::Presets,
                WindowKind::Dynamic,
            ]
        );
        assert!(
            !WindowTab::Pools.kinds().contains(&WindowKind::Presets),
            "the multi-type Presets window lives under its own tab"
        );
        for kind in WindowTab::Presets.kinds() {
            assert_eq!(kind.title(), kind.title());
            assert!(WindowKind::ALL.contains(kind));
        }
        assert_eq!(WindowKind::Dynamic.title(), "Dynamic");
    }

    #[test]
    fn the_encoder_bar_is_a_landscape_window_in_common_and_tools() {
        assert_eq!(WindowKind::EncoderBar.title(), "Encoder Bar");
        let (width, height) = WindowKind::EncoderBar.default_size();
        assert!(width > height, "the default encoder bar is landscape");
        assert_eq!((width, height), (8, 3));
        assert_eq!(WindowKind::EncoderBar.min_size(), (4, 2));
        assert!(WindowTab::Common.kinds().contains(&WindowKind::EncoderBar));
        assert!(WindowTab::Tools.kinds().contains(&WindowKind::EncoderBar));
        let titles: Vec<&str> = WindowKind::ALL.iter().map(|kind| kind.title()).collect();
        let mut sorted = titles.clone();
        sorted.sort_unstable();
        assert_eq!(titles, sorted, "the All tab stays alphabetical");
    }

    #[test]
    fn every_window_has_a_fitting_default_and_minimum() {
        for kind in WindowKind::ALL {
            let (width, height) = kind.default_size();
            let (min_width, min_height) = kind.min_size();
            assert!(width <= COLUMNS && height <= ROWS, "{kind:?}");
            assert!(min_width <= width && min_height <= height, "{kind:?}");
            assert!(min_width > 0 && min_height > 0, "{kind:?}");
        }
    }

    #[test]
    fn every_kind_is_in_all_and_every_tab_is_a_subset() {
        for tab in WindowTab::ALL {
            let kinds = tab.kinds();
            assert!(!kinds.is_empty(), "{tab:?}");
            for kind in kinds {
                assert!(WindowKind::ALL.contains(kind), "{tab:?} contains {kind:?}");
            }
            let mut unique = kinds.to_vec();
            unique.sort();
            unique.dedup();
            assert_eq!(unique.len(), kinds.len(), "{tab:?} has duplicates");
        }
        assert_eq!(WindowTab::All.kinds().len(), WindowKind::ALL.len());
        let titles: Vec<_> = WindowTab::All
            .kinds()
            .iter()
            .map(|kind| kind.title())
            .collect();
        let mut sorted = titles.clone();
        sorted.sort_unstable();
        assert_eq!(titles, sorted, "the All tab is alphabetical");
    }
}
