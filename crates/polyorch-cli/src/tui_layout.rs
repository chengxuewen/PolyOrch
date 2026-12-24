//! Pure TUI pane layout geometry and panel state for the IDE workbench.

use ratatui::layout::{Constraint, Direction, Layout, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaneId {
    Workspace,
    Files,
    Main,
    Logs,
}

impl PaneId {
    pub(crate) fn index(self) -> usize {
        match self {
            PaneId::Workspace => 0,
            PaneId::Files => 1,
            PaneId::Main => 2,
            PaneId::Logs => 3,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            PaneId::Workspace => "Workspace",
            PaneId::Files => "Files",
            PaneId::Main => "Main",
            PaneId::Logs => "Logs",
        }
    }

    pub(crate) fn region(self) -> u8 {
        match self {
            PaneId::Workspace | PaneId::Files => 0,
            PaneId::Main | PaneId::Logs => 1,
        }
    }

    pub(crate) fn is_visible(self, mode: LayoutMode, state: PanelState) -> bool {
        match mode {
            LayoutMode::Ide => {
                let Some(zoom) = state.zoomed else {
                    return true;
                };
                if self.region() != zoom.region() {
                    return true;
                }
                self == zoom
            }
            LayoutMode::Compact | LayoutMode::Stacked | LayoutMode::Single => {
                !matches!(self, PaneId::Files)
            }
        }
    }

    pub(crate) fn cycle_visible(
        self,
        mode: LayoutMode,
        state: PanelState,
        forward: bool,
    ) -> PaneId {
        let order = [PaneId::Workspace, PaneId::Files, PaneId::Main, PaneId::Logs];
        let visible: Vec<PaneId> = order
            .into_iter()
            .filter(|pane| pane.is_visible(mode, state))
            .collect();
        if visible.is_empty() {
            return PaneId::Main;
        }
        let Some(pos) = visible.iter().position(|pane| *pane == self) else {
            return visible[0];
        };
        let next = if forward {
            (pos + 1) % visible.len()
        } else {
            (pos + visible.len() - 1) % visible.len()
        };
        visible[next]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PanelState {
    /// Per-pane collapse state, indexed by PaneId::index; Main is never collapsed.
    pub collapsed: [bool; 4],
    /// Temporary within-region zoom; toggled by `z`.
    pub zoomed: Option<PaneId>,
    pub last_sidebar_focus: PaneId,
}

impl Default for PanelState {
    fn default() -> Self {
        Self {
            collapsed: [false; 4],
            zoomed: None,
            last_sidebar_focus: PaneId::Workspace,
        }
    }
}

impl PanelState {
    pub(crate) fn is_collapsed(&self, pane: PaneId) -> bool {
        pane != PaneId::Main && self.collapsed[pane.index()]
    }

    pub(crate) fn set_collapsed(&mut self, pane: PaneId, collapsed: bool) {
        if pane != PaneId::Main {
            self.collapsed[pane.index()] = collapsed;
        }
    }

    pub(crate) fn sidebar_both_collapsed(&self) -> bool {
        self.is_collapsed(PaneId::Workspace) && self.is_collapsed(PaneId::Files)
    }

    #[cfg(test)]
    pub(crate) fn with_collapsed(mut self, pane: PaneId) -> Self {
        self.set_collapsed(pane, true);
        self
    }

    #[cfg(test)]
    pub(crate) fn with_zoomed(mut self, pane: PaneId) -> Self {
        self.zoomed = Some(pane);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayoutMode {
    Ide,
    Compact,
    Stacked,
    Single,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LayoutAreas {
    pub header: Rect,
    pub body: Rect,
    pub footer_status: Option<Rect>,
    pub footer_hints: Option<Rect>,
    pub panes: [Rect; 4],
    pub inner: [Rect; 4],
    pub rail: Option<Rect>,
    pub mode: LayoutMode,
}

impl LayoutAreas {
    pub(crate) fn pane(&self, id: PaneId) -> Rect {
        self.panes[id.index()]
    }

    pub(crate) fn inner_pane(&self, id: PaneId) -> Rect {
        self.inner[id.index()]
    }
}

pub(crate) fn pane_inner(outer: Rect) -> Rect {
    if outer.width < 2 || outer.height < 2 {
        Rect::ZERO
    } else {
        Rect::new(outer.x + 1, outer.y + 1, outer.width - 2, outer.height - 2)
    }
}

pub(crate) fn normalize_focus(focus: PaneId, mode: LayoutMode, state: PanelState) -> PaneId {
    if focus.is_visible(mode, state) {
        return focus;
    }
    if mode != LayoutMode::Ide {
        return match focus {
            PaneId::Files => PaneId::Workspace,
            other => other,
        };
    }
    if let Some(zoom) = state.zoomed {
        if focus.region() == zoom.region() {
            return zoom;
        }
    }
    if focus == PaneId::Files {
        return PaneId::Workspace;
    }
    PaneId::Main
}

pub(crate) fn layout_areas(area: Rect, focus: PaneId, state: PanelState) -> Option<LayoutAreas> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let header_rows = if area.height >= 12 {
        3
    } else if area.height >= 8 {
        2
    } else {
        1
    }
    .min(area.height);
    let remaining = area.height - header_rows;
    let footer_rows = if remaining >= 4 {
        2
    } else if remaining >= 1 {
        1
    } else {
        0
    };
    let body_h = remaining - footer_rows;
    let header = Rect::new(area.x, area.y, area.width, header_rows);
    let body = Rect::new(area.x, area.y + header_rows, area.width, body_h);
    let footer_y = area.y + header_rows + body_h;
    let (footer_status, footer_hints) = match footer_rows {
        2 => (
            Some(Rect::new(area.x, footer_y, area.width, 1)),
            Some(Rect::new(area.x, footer_y + 1, area.width, 1)),
        ),
        1 => (None, Some(Rect::new(area.x, footer_y, area.width, 1))),
        _ => (None, None),
    };
    let mut panes = [Rect::ZERO; 4];
    let mut rail = None;
    let mode = if area.width >= 100 && body_h >= 18 {
        let w = area.width;
        let sidebar_w = ((w as u32 * 30) / 100).clamp(28, 48) as u16;
        let sidebar_w = sidebar_w.min(w);
        let sidebar_zoom = state
            .zoomed
            .filter(|p| matches!(p, PaneId::Workspace | PaneId::Files));
        if sidebar_zoom.is_none() && state.sidebar_both_collapsed() {
            // Both sidebar panes collapsed: show a 1-column clickable recovery rail.
            rail = Some(Rect::new(area.x, body.y, 1, body_h));
            panes[PaneId::Main.index()] = Rect::new(area.x + 1, body.y, w - 1, body_h);
        } else {
            if let Some(p) = sidebar_zoom {
                panes[p.index()] = Rect::new(area.x, body.y, sidebar_w, body_h);
            } else if state.is_collapsed(PaneId::Workspace) {
                panes[PaneId::Workspace.index()] = Rect::new(area.x, body.y, sidebar_w, 1);
                panes[PaneId::Files.index()] = Rect::new(area.x, body.y + 1, sidebar_w, body_h - 1);
            } else if state.is_collapsed(PaneId::Files) {
                panes[PaneId::Workspace.index()] = Rect::new(area.x, body.y, sidebar_w, body_h - 1);
                panes[PaneId::Files.index()] = Rect::new(area.x, body.y + body_h - 1, sidebar_w, 1);
            } else {
                let workspace_h = (body_h as u32 * 55 / 100) as u16;
                let files_h = body_h - workspace_h;
                panes[PaneId::Workspace.index()] =
                    Rect::new(area.x, body.y, sidebar_w, workspace_h);
                panes[PaneId::Files.index()] =
                    Rect::new(area.x, body.y + workspace_h, sidebar_w, files_h);
            }
            let right_x = area.x + sidebar_w;
            let right_w = w - sidebar_w;
            if let Some(p) = state
                .zoomed
                .filter(|p| matches!(p, PaneId::Main | PaneId::Logs))
            {
                panes[p.index()] = Rect::new(right_x, body.y, right_w, body_h);
            } else if state.is_collapsed(PaneId::Logs) {
                panes[PaneId::Main.index()] = Rect::new(right_x, body.y, right_w, body_h - 1);
                panes[PaneId::Logs.index()] = Rect::new(right_x, body.y + body_h - 1, right_w, 1);
            } else {
                let main_h = (body_h as u32 * 60 / 100) as u16;
                panes[PaneId::Main.index()] = Rect::new(right_x, body.y, right_w, main_h);
                panes[PaneId::Logs.index()] =
                    Rect::new(right_x, body.y + main_h, right_w, body_h - main_h);
            }
        }
        if rail.is_some() {
            if let Some(p) = state
                .zoomed
                .filter(|p| matches!(p, PaneId::Main | PaneId::Logs))
            {
                panes[p.index()] = Rect::new(area.x + 1, body.y, w - 1, body_h);
            } else if state.is_collapsed(PaneId::Logs) {
                panes[PaneId::Main.index()] = Rect::new(area.x + 1, body.y, w - 1, body_h - 1);
                panes[PaneId::Logs.index()] = Rect::new(area.x + 1, body.y + body_h - 1, w - 1, 1);
            } else {
                let main_h = (body_h as u32 * 60 / 100) as u16;
                panes[PaneId::Main.index()] = Rect::new(area.x + 1, body.y, w - 1, main_h);
                panes[PaneId::Logs.index()] =
                    Rect::new(area.x + 1, body.y + main_h, w - 1, body_h - main_h);
            }
        }
        LayoutMode::Ide
    } else if area.width >= 64 && body_h >= 5 {
        let chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(28),
                Constraint::Percentage(30),
                Constraint::Percentage(42),
            ])
            .split(body);
        if chunks.len() == 3 {
            panes[PaneId::Workspace.index()] = chunks[0];
            panes[PaneId::Main.index()] = chunks[1];
            panes[PaneId::Logs.index()] = chunks[2];
        }
        LayoutMode::Compact
    } else if area.width < 64 && body_h >= 9 {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Percentage(30),
                Constraint::Percentage(30),
                Constraint::Percentage(40),
            ])
            .split(body);
        if chunks.len() == 3 {
            panes[PaneId::Workspace.index()] = chunks[0];
            panes[PaneId::Main.index()] = chunks[1];
            panes[PaneId::Logs.index()] = chunks[2];
        }
        LayoutMode::Stacked
    } else {
        let normalized = normalize_focus(focus, LayoutMode::Single, state);
        panes[normalized.index()] = body;
        LayoutMode::Single
    };
    let inner = panes.map(pane_inner);
    Some(LayoutAreas {
        header,
        body,
        footer_status,
        footer_hints,
        panes,
        inner,
        rail,
        mode,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::new(0, 0, 100, 30)
    }

    #[test]
    fn ide_layout_geometry_at_100x30() {
        let layout = layout_areas(area(), PaneId::Workspace, PanelState::default()).unwrap();
        assert_eq!(layout.mode, LayoutMode::Ide);
        assert_eq!(layout.rail, None);
        assert_eq!(layout.pane(PaneId::Workspace), Rect::new(0, 3, 30, 13));
        assert_eq!(layout.pane(PaneId::Files), Rect::new(0, 16, 30, 12));
        assert_eq!(layout.pane(PaneId::Main), Rect::new(30, 3, 70, 15));
        assert_eq!(layout.pane(PaneId::Logs), Rect::new(30, 18, 70, 10));
        assert_eq!(
            layout.inner_pane(PaneId::Workspace),
            Rect::new(1, 4, 28, 11)
        );
        assert_eq!(layout.inner_pane(PaneId::Files), Rect::new(1, 17, 28, 10));
        assert_eq!(layout.inner_pane(PaneId::Main), Rect::new(31, 4, 68, 13));
        assert_eq!(layout.inner_pane(PaneId::Logs), Rect::new(31, 19, 68, 8));
    }

    #[test]
    fn ide_layout_boundary_requires_100x23_or_higher() {
        assert_eq!(
            layout_areas(
                Rect::new(0, 0, 100, 22),
                PaneId::Workspace,
                PanelState::default()
            )
            .unwrap()
            .mode,
            LayoutMode::Compact
        );
        assert_eq!(
            layout_areas(
                Rect::new(0, 0, 99, 30),
                PaneId::Workspace,
                PanelState::default()
            )
            .unwrap()
            .mode,
            LayoutMode::Compact
        );
        assert_eq!(
            layout_areas(
                Rect::new(0, 0, 100, 23),
                PaneId::Workspace,
                PanelState::default()
            )
            .unwrap()
            .mode,
            LayoutMode::Ide
        );
        assert_eq!(
            layout_areas(
                Rect::new(0, 0, 120, 40),
                PaneId::Workspace,
                PanelState::default()
            )
            .unwrap()
            .pane(PaneId::Workspace)
            .width,
            36
        );
    }

    #[test]
    fn ide_layout_hides_files_in_compact_stacked_single() {
        for (w, h, mode) in [
            (70, 20, LayoutMode::Compact),
            (50, 20, LayoutMode::Stacked),
            (40, 10, LayoutMode::Single),
        ] {
            let layout = layout_areas(
                Rect::new(0, 0, w, h),
                PaneId::Workspace,
                PanelState::default(),
            )
            .unwrap();
            assert_eq!(layout.mode, mode);
            assert_eq!(layout.pane(PaneId::Files), Rect::ZERO);
        }
    }

    #[test]
    fn ide_single_compact_stacked_tab_cycle_does_not_trap() {
        let state = PanelState::default();
        for (w, h) in [(70, 20), (50, 20), (40, 10)] {
            let mode = layout_areas(Rect::new(0, 0, w, h), PaneId::Workspace, state)
                .unwrap()
                .mode;
            assert_eq!(
                PaneId::Workspace.cycle_visible(mode, state, true),
                PaneId::Main
            );
            assert_eq!(PaneId::Main.cycle_visible(mode, state, true), PaneId::Logs);
            assert_eq!(
                PaneId::Logs.cycle_visible(mode, state, true),
                PaneId::Workspace
            );
            assert_eq!(
                PaneId::Workspace.cycle_visible(mode, state, false),
                PaneId::Logs
            );
        }
    }

    #[test]
    fn ide_workspace_collapse_shows_one_line_stub_and_files_fills() {
        let state = PanelState::default().with_collapsed(PaneId::Workspace);
        let layout = layout_areas(area(), PaneId::Workspace, state).unwrap();
        assert_eq!(layout.pane(PaneId::Workspace), Rect::new(0, 3, 30, 1));
        assert_eq!(layout.inner_pane(PaneId::Workspace), Rect::ZERO);
        assert_eq!(layout.pane(PaneId::Files), Rect::new(0, 4, 30, 24));
        assert_eq!(layout.inner_pane(PaneId::Files), Rect::new(1, 5, 28, 22));
        assert_eq!(layout.pane(PaneId::Main), Rect::new(30, 3, 70, 15));
    }

    #[test]
    fn ide_files_collapse_shows_bottom_stub_and_workspace_fills() {
        let state = PanelState::default().with_collapsed(PaneId::Files);
        let layout = layout_areas(area(), PaneId::Files, state).unwrap();
        assert_eq!(layout.pane(PaneId::Workspace), Rect::new(0, 3, 30, 24));
        assert_eq!(layout.pane(PaneId::Files), Rect::new(0, 27, 30, 1));
        assert_eq!(layout.inner_pane(PaneId::Files), Rect::ZERO);
        assert_eq!(layout.pane(PaneId::Main), Rect::new(30, 3, 70, 15));
    }

    #[test]
    fn ide_both_sidebar_collapsed_shows_one_column_rail() {
        let state = PanelState::default()
            .with_collapsed(PaneId::Workspace)
            .with_collapsed(PaneId::Files);
        let layout = layout_areas(area(), PaneId::Main, state).unwrap();
        assert_eq!(layout.rail, Some(Rect::new(0, 3, 1, 25)));
        assert_eq!(layout.pane(PaneId::Workspace), Rect::ZERO);
        assert_eq!(layout.pane(PaneId::Files), Rect::ZERO);
        assert_eq!(layout.pane(PaneId::Main), Rect::new(1, 3, 99, 15));
        assert_eq!(layout.pane(PaneId::Logs), Rect::new(1, 18, 99, 10));
        assert!(PaneId::Workspace.is_visible(LayoutMode::Ide, state));
        assert!(PaneId::Files.is_visible(LayoutMode::Ide, state));
        assert_eq!(
            PaneId::Main.cycle_visible(LayoutMode::Ide, state, true),
            PaneId::Logs
        );
        assert_eq!(
            PaneId::Logs.cycle_visible(LayoutMode::Ide, state, true),
            PaneId::Workspace
        );
    }

    #[test]
    fn ide_logs_collapse_keeps_one_line_stub_and_main_fills() {
        let state = PanelState::default().with_collapsed(PaneId::Logs);
        let layout = layout_areas(area(), PaneId::Main, state).unwrap();
        assert_eq!(layout.pane(PaneId::Workspace), Rect::new(0, 3, 30, 13));
        assert_eq!(layout.pane(PaneId::Files), Rect::new(0, 16, 30, 12));
        assert_eq!(layout.pane(PaneId::Main), Rect::new(30, 3, 70, 24));
        assert_eq!(layout.pane(PaneId::Logs), Rect::new(30, 27, 70, 1));
        assert_eq!(layout.inner_pane(PaneId::Logs), Rect::ZERO);
    }

    #[test]
    fn ide_zoom_right_region_keeps_sidebar_and_hides_sibling() {
        let mut state = PanelState::default().with_zoomed(PaneId::Main);
        let layout = layout_areas(area(), PaneId::Main, state).unwrap();
        assert_eq!(layout.pane(PaneId::Workspace), Rect::new(0, 3, 30, 13));
        assert_eq!(layout.pane(PaneId::Files), Rect::new(0, 16, 30, 12));
        assert_eq!(layout.pane(PaneId::Main), Rect::new(30, 3, 70, 25));
        assert_eq!(layout.pane(PaneId::Logs), Rect::ZERO);
        assert!(!PaneId::Logs.is_visible(LayoutMode::Ide, state));
        assert_eq!(
            PaneId::Main.cycle_visible(LayoutMode::Ide, state, true),
            PaneId::Workspace
        );

        state.zoomed = Some(PaneId::Logs);
        let layout = layout_areas(area(), PaneId::Logs, state).unwrap();
        assert_eq!(layout.pane(PaneId::Main), Rect::ZERO);
        assert_eq!(layout.pane(PaneId::Logs), Rect::new(30, 3, 70, 25));
        assert!(!PaneId::Main.is_visible(LayoutMode::Ide, state));
    }

    #[test]
    fn ide_zoom_left_region_keeps_right_region_and_hides_sibling() {
        let state = PanelState::default().with_zoomed(PaneId::Workspace);
        let layout = layout_areas(area(), PaneId::Workspace, state).unwrap();
        assert_eq!(layout.pane(PaneId::Workspace), Rect::new(0, 3, 30, 25));
        assert_eq!(layout.pane(PaneId::Files), Rect::ZERO);
        assert_eq!(layout.pane(PaneId::Main), Rect::new(30, 3, 70, 15));
        assert_eq!(layout.pane(PaneId::Logs), Rect::new(30, 18, 70, 10));
        assert!(!PaneId::Files.is_visible(LayoutMode::Ide, state));
    }

    #[test]
    fn ide_zoom_toggle_restores_collapsed_flags() {
        let mut state = PanelState::default()
            .with_collapsed(PaneId::Files)
            .with_collapsed(PaneId::Logs)
            .with_zoomed(PaneId::Main);
        let zoomed = layout_areas(area(), PaneId::Main, state).unwrap();
        assert_eq!(zoomed.pane(PaneId::Logs), Rect::ZERO);
        assert_eq!(zoomed.pane(PaneId::Files), Rect::new(0, 27, 30, 1));
        state.zoomed = None;
        let restored = layout_areas(area(), PaneId::Main, state).unwrap();
        assert_eq!(restored.pane(PaneId::Main), Rect::new(30, 3, 70, 24));
        assert_eq!(restored.pane(PaneId::Logs), Rect::new(30, 27, 70, 1));
    }

    #[test]
    fn ide_fallback_retains_state_and_focus_normalizes_on_return() {
        let state = PanelState::default()
            .with_collapsed(PaneId::Workspace)
            .with_collapsed(PaneId::Files)
            .with_zoomed(PaneId::Main);
        let fallback = layout_areas(Rect::new(0, 0, 60, 20), PaneId::Files, state).unwrap();
        assert_eq!(fallback.mode, LayoutMode::Stacked);
        assert_eq!(fallback.pane(PaneId::Files), Rect::ZERO);
        assert_eq!(
            normalize_focus(PaneId::Files, LayoutMode::Stacked, state),
            PaneId::Workspace
        );
        let back = layout_areas(area(), PaneId::Main, state).unwrap();
        assert_eq!(back.mode, LayoutMode::Ide);
        assert_eq!(back.rail, Some(Rect::new(0, 3, 1, 25)));
        assert_eq!(back.pane(PaneId::Main), Rect::new(1, 3, 99, 25));
    }

    #[test]
    fn ide_tiny_and_zero_are_safe() {
        assert!(layout_areas(
            Rect::new(0, 0, 0, 0),
            PaneId::Workspace,
            PanelState::default()
        )
        .is_none());
        assert!(layout_areas(
            Rect::new(0, 0, 1, 1),
            PaneId::Workspace,
            PanelState::default()
        )
        .is_some());
    }
}
