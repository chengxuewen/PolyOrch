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

    pub(crate) fn is_visible(self, mode: LayoutMode, state: PanelState) -> bool {
        match mode {
            LayoutMode::Ide => {
                let sidebar = state.sidebar_visible;
                let logs = state.logs_visible;
                let max = state.maximized.filter(|p| match p {
                    PaneId::Workspace | PaneId::Files => sidebar,
                    PaneId::Logs => logs,
                    PaneId::Main => true,
                });
                match self {
                    PaneId::Workspace | PaneId::Files => {
                        sidebar
                            && max
                                .map(|p| {
                                    !matches!(p, PaneId::Workspace | PaneId::Files) || p == self
                                })
                                .unwrap_or(true)
                    }
                    PaneId::Main => max
                        .map(|p| !matches!(p, PaneId::Logs) || p == self)
                        .unwrap_or(true),
                    PaneId::Logs => {
                        logs && max
                            .map(|p| !matches!(p, PaneId::Main) || p == self)
                            .unwrap_or(true)
                    }
                }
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
    pub sidebar_visible: bool,
    pub logs_visible: bool,
    pub maximized: Option<PaneId>,
    pub last_sidebar_focus: PaneId,
}

impl Default for PanelState {
    fn default() -> Self {
        Self {
            sidebar_visible: true,
            logs_visible: true,
            maximized: None,
            last_sidebar_focus: PaneId::Workspace,
        }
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
    if !state.sidebar_visible && matches!(focus, PaneId::Workspace | PaneId::Files) {
        return PaneId::Main;
    }
    if !state.logs_visible && focus == PaneId::Logs {
        return PaneId::Main;
    }
    if let Some(max) = state.maximized {
        if matches!(max, PaneId::Workspace | PaneId::Files)
            && matches!(focus, PaneId::Files | PaneId::Workspace)
        {
            return max;
        }
        if max == PaneId::Main && focus == PaneId::Logs {
            return PaneId::Main;
        }
        if max == PaneId::Logs && focus == PaneId::Main {
            return PaneId::Logs;
        }
    }
    if state.sidebar_visible {
        PaneId::Workspace
    } else {
        PaneId::Main
    }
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
    let mode = if area.width >= 100 && body_h >= 18 {
        let w = area.width;
        let sidebar_w = ((w as u32 * 30) / 100).clamp(28, 48) as u16;
        let sidebar_w = sidebar_w.min(w);
        let main_w = w - sidebar_w;
        let effective_max = state.maximized.filter(|p| match p {
            PaneId::Workspace | PaneId::Files => state.sidebar_visible,
            PaneId::Logs => state.logs_visible,
            PaneId::Main => true,
        });
        if state.sidebar_visible {
            if let Some(p) =
                effective_max.filter(|p| matches!(p, PaneId::Workspace | PaneId::Files))
            {
                panes[p.index()] = Rect::new(area.x, body.y, sidebar_w, body_h);
            } else {
                let workspace_h = (body_h as u32 * 55 / 100) as u16;
                let files_h = body_h - workspace_h;
                panes[PaneId::Workspace.index()] =
                    Rect::new(area.x, body.y, sidebar_w, workspace_h);
                panes[PaneId::Files.index()] =
                    Rect::new(area.x, body.y + workspace_h, sidebar_w, files_h);
            }
        }
        let right_x = area.x + if state.sidebar_visible { sidebar_w } else { 0 };
        let right_w = if state.sidebar_visible { main_w } else { w };
        if let Some(p) = effective_max.filter(|p| matches!(p, PaneId::Main | PaneId::Logs)) {
            panes[p.index()] = Rect::new(right_x, body.y, right_w, body_h);
        } else {
            let main_h = (body_h as u32 * 60 / 100) as u16;
            if state.logs_visible {
                panes[PaneId::Main.index()] = Rect::new(right_x, body.y, right_w, main_h);
                panes[PaneId::Logs.index()] =
                    Rect::new(right_x, body.y + main_h, right_w, body_h - main_h);
            } else {
                panes[PaneId::Main.index()] = Rect::new(right_x, body.y, right_w, body_h);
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
        mode,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ide_layout_geometry_at_100x30() {
        let layout = layout_areas(
            Rect::new(0, 0, 100, 30),
            PaneId::Workspace,
            PanelState::default(),
        )
        .unwrap();
        assert_eq!(layout.mode, LayoutMode::Ide);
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
    fn ide_sidebar_toggle_expands_main_and_logs() {
        let state = PanelState {
            sidebar_visible: false,
            ..Default::default()
        };
        let layout = layout_areas(Rect::new(0, 0, 100, 30), PaneId::Main, state).unwrap();
        assert_eq!(layout.pane(PaneId::Workspace), Rect::ZERO);
        assert_eq!(layout.pane(PaneId::Files), Rect::ZERO);
        assert_eq!(layout.pane(PaneId::Main), Rect::new(0, 3, 100, 15));
        assert_eq!(layout.pane(PaneId::Logs), Rect::new(0, 18, 100, 10));
    }

    #[test]
    fn ide_logs_toggle_expands_main_and_both_hidden_fills_body() {
        let mut state = PanelState {
            logs_visible: false,
            ..Default::default()
        };
        let layout = layout_areas(Rect::new(0, 0, 100, 30), PaneId::Main, state).unwrap();
        assert_eq!(layout.pane(PaneId::Workspace), Rect::new(0, 3, 30, 13));
        assert_eq!(layout.pane(PaneId::Files), Rect::new(0, 16, 30, 12));
        assert_eq!(layout.pane(PaneId::Main), Rect::new(30, 3, 70, 25));
        assert_eq!(layout.pane(PaneId::Logs), Rect::ZERO);
        state.sidebar_visible = false;
        let layout = layout_areas(Rect::new(0, 0, 100, 30), PaneId::Main, state).unwrap();
        assert_eq!(layout.pane(PaneId::Main), Rect::new(0, 3, 100, 25));
    }

    #[test]
    fn ide_maximize_right_region_keeps_sidebar_and_left_region_keeps_right() {
        let mut state = PanelState {
            maximized: Some(PaneId::Main),
            ..Default::default()
        };
        let layout = layout_areas(Rect::new(0, 0, 100, 30), PaneId::Main, state).unwrap();
        assert_eq!(layout.pane(PaneId::Workspace), Rect::new(0, 3, 30, 13));
        assert_eq!(layout.pane(PaneId::Files), Rect::new(0, 16, 30, 12));
        assert_eq!(layout.pane(PaneId::Main), Rect::new(30, 3, 70, 25));
        assert_eq!(layout.pane(PaneId::Logs), Rect::ZERO);
        assert!(!PaneId::Logs.is_visible(LayoutMode::Ide, state));
        assert_eq!(
            PaneId::Main.cycle_visible(LayoutMode::Ide, state, true),
            PaneId::Workspace
        );

        state.maximized = Some(PaneId::Workspace);
        let layout = layout_areas(Rect::new(0, 0, 100, 30), PaneId::Workspace, state).unwrap();
        assert_eq!(layout.pane(PaneId::Workspace), Rect::new(0, 3, 30, 25));
        assert_eq!(layout.pane(PaneId::Files), Rect::ZERO);
        assert_eq!(layout.pane(PaneId::Main), Rect::new(30, 3, 70, 15));
        assert_eq!(layout.pane(PaneId::Logs), Rect::new(30, 18, 70, 10));
    }

    #[test]
    fn ide_maximize_toggle_restore_preserved_flags() {
        let mut state = PanelState {
            sidebar_visible: false,
            maximized: Some(PaneId::Main),
            ..Default::default()
        };
        let layout = layout_areas(Rect::new(0, 0, 100, 30), PaneId::Main, state).unwrap();
        assert_eq!(layout.pane(PaneId::Main), Rect::new(0, 3, 100, 25));
        assert_eq!(layout.pane(PaneId::Logs), Rect::ZERO);
        state.maximized = None;
        let restored = layout_areas(Rect::new(0, 0, 100, 30), PaneId::Main, state).unwrap();
        assert_eq!(restored.pane(PaneId::Main), Rect::new(0, 3, 100, 15));
        assert_eq!(restored.pane(PaneId::Logs), Rect::new(0, 18, 100, 10));
    }

    #[test]
    fn ide_show_same_region_sibling_while_maximized_clears_maximize_and_focuses_it() {
        // App applies this transition; layout/normalize must agree on visibility and fallback.
        let mut state = PanelState {
            maximized: Some(PaneId::Main),
            ..Default::default()
        };
        assert!(!PaneId::Logs.is_visible(LayoutMode::Ide, state));
        state.maximized = None;
        state.logs_visible = true;
        assert!(PaneId::Logs.is_visible(LayoutMode::Ide, state));
        assert_eq!(
            normalize_focus(PaneId::Logs, LayoutMode::Ide, state),
            PaneId::Logs
        );
    }

    #[test]
    fn ide_other_region_show_preserves_maximize_and_reopen_focus() {
        let mut state = PanelState {
            sidebar_visible: false,
            maximized: Some(PaneId::Main),
            ..Default::default()
        };
        assert!(PaneId::Main.is_visible(LayoutMode::Ide, state));
        state.sidebar_visible = true;
        state.last_sidebar_focus = PaneId::Files;
        assert!(PaneId::Main.is_visible(LayoutMode::Ide, state));
        assert_eq!(
            normalize_focus(PaneId::Files, LayoutMode::Ide, state),
            PaneId::Files
        );
        assert_eq!(
            normalize_focus(PaneId::Logs, LayoutMode::Ide, state),
            PaneId::Main
        );
    }

    #[test]
    fn ide_hide_maximized_pane_clears_maximize_and_falls_back() {
        let state = PanelState {
            logs_visible: false,
            maximized: Some(PaneId::Logs),
            ..Default::default()
        };
        let effective = state.maximized.filter(|p| match p {
            PaneId::Workspace | PaneId::Files => state.sidebar_visible,
            PaneId::Logs => state.logs_visible,
            PaneId::Main => true,
        });
        assert!(effective.is_none());
        assert_eq!(
            normalize_focus(PaneId::Logs, LayoutMode::Ide, state),
            PaneId::Main
        );
    }

    #[test]
    fn ide_fallback_retains_state_and_focus_normalizes_on_return() {
        let state = PanelState {
            sidebar_visible: false,
            logs_visible: false,
            maximized: Some(PaneId::Main),
            ..Default::default()
        };
        let fallback = layout_areas(Rect::new(0, 0, 60, 20), PaneId::Files, state).unwrap();
        assert_eq!(fallback.mode, LayoutMode::Stacked);
        assert_eq!(fallback.pane(PaneId::Files), Rect::ZERO);
        assert_eq!(
            normalize_focus(PaneId::Files, LayoutMode::Stacked, state),
            PaneId::Workspace
        );
        let back = layout_areas(Rect::new(0, 0, 100, 30), PaneId::Main, state).unwrap();
        assert_eq!(back.mode, LayoutMode::Ide);
        assert_eq!(back.pane(PaneId::Main), Rect::new(0, 3, 100, 25));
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
