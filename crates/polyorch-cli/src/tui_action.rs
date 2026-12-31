//! Single action/verb metadata registry for the full-screen TUI.

use std::collections::BTreeMap;

pub(crate) const INSTALL_PREFIX_REQUIRED_REASON: &str = "install prefix is not configured: pass --prefix or set targets.<id>.actions.install.prefix in config";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TargetCapability {
    Known {
        verbs: Vec<String>,
        disabled: BTreeMap<String, String>,
    },
    Unknown,
}

impl TargetCapability {
    #[cfg(test)]
    pub(crate) fn known(verbs: Vec<String>) -> Self {
        Self::Known {
            verbs,
            disabled: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ActionDef {
    pub(crate) id: &'static str,
    pub(crate) title: &'static str,
    pub(crate) shortcut: Option<&'static str>,
    pub(crate) footer_label: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TargetVerbDef {
    pub(crate) verb: &'static str,
    pub(crate) action_id: &'static str,
    pub(crate) title: &'static str,
    pub(crate) shortcut: &'static str,
    pub(crate) footer_label: &'static str,
    pub(crate) unsupported_reason: &'static str,
}

pub(crate) static TARGET_VERBS: &[TargetVerbDef] = &[
    TargetVerbDef {
        verb: "configure",
        action_id: "target.configure",
        title: "Configure target",
        shortcut: "C",
        footer_label: "Configure",
        unsupported_reason: "adapter does not support verb `configure`",
    },
    TargetVerbDef {
        verb: "build",
        action_id: "target.build",
        title: "Build target",
        shortcut: "b",
        footer_label: "Build",
        unsupported_reason: "adapter does not support verb `build`",
    },
    TargetVerbDef {
        verb: "test",
        action_id: "target.test",
        title: "Test target",
        shortcut: "t",
        footer_label: "Test",
        unsupported_reason: "adapter does not support verb `test`",
    },
    TargetVerbDef {
        verb: "pack",
        action_id: "target.pack",
        title: "Pack target",
        shortcut: "p",
        footer_label: "Pack",
        unsupported_reason: "adapter does not support verb `pack`",
    },
    TargetVerbDef {
        verb: "run",
        action_id: "target.run",
        title: "Run target",
        shortcut: "r",
        footer_label: "Run",
        unsupported_reason: "adapter does not support verb `run`",
    },
    TargetVerbDef {
        verb: "clean",
        action_id: "target.clean",
        title: "Clean target",
        shortcut: "c",
        footer_label: "Clean",
        unsupported_reason: "adapter does not support verb `clean`",
    },
    TargetVerbDef {
        verb: "install",
        action_id: "target.install",
        title: "Install target",
        shortcut: "i",
        footer_label: "Install",
        unsupported_reason: "adapter does not support verb `install`",
    },
    TargetVerbDef {
        verb: "deploy",
        action_id: "target.deploy",
        title: "Deploy target",
        shortcut: "D",
        footer_label: "Deploy",
        unsupported_reason: "adapter does not support verb `deploy`",
    },
];

const TARGET_ACTION_IDS: [&str; 8] = [
    "target.configure",
    "target.build",
    "target.test",
    "target.pack",
    "target.run",
    "target.clean",
    "target.install",
    "target.deploy",
];

static NON_TARGET_ACTIONS: &[ActionDef] = &[
    ActionDef {
        id: "task.run",
        title: "Run task",
        shortcut: Some("r"),
        footer_label: "Run",
    },
    ActionDef {
        id: "deps.install",
        title: "Install dependencies",
        shortcut: Some("i"),
        footer_label: "Install",
    },
    ActionDef {
        id: "deps.verify",
        title: "Verify dependencies",
        shortcut: Some("v"),
        footer_label: "Verify",
    },
    ActionDef {
        id: "staging.clean",
        title: "Clean stale staging root",
        shortcut: Some("S"),
        footer_label: "Clean staging",
    },
    ActionDef {
        id: "env.activate",
        title: "Activate environment",
        shortcut: Some("a"),
        footer_label: "Activate",
    },
    ActionDef {
        id: "env.reset",
        title: "Reset environment to default",
        shortcut: Some("d"),
        footer_label: "Reset",
    },
    ActionDef {
        id: "parallel.settings",
        title: "Parallel settings",
        shortcut: None,
        footer_label: "Parallel",
    },
    ActionDef {
        id: "execution.cancel",
        title: "Cancel execution",
        shortcut: Some("x"),
        footer_label: "Cancel",
    },
    ActionDef {
        id: "view.refresh",
        title: "Refresh workspace",
        shortcut: Some("F5"),
        footer_label: "Refresh",
    },
    ActionDef {
        id: "view.filter",
        title: "Filter workspace outline",
        shortcut: Some("/"),
        footer_label: "Filter",
    },
    ActionDef {
        id: "logs.clear",
        title: "Clear logs",
        shortcut: Some("l"),
        footer_label: "Clear",
    },
    ActionDef {
        id: "logs.toggle_follow",
        title: "Toggle log follow",
        shortcut: Some("f"),
        footer_label: "Follow",
    },
    ActionDef {
        id: "logs.toggle_wrap",
        title: "Toggle log wrap",
        shortcut: Some("w"),
        footer_label: "Wrap",
    },
    ActionDef {
        id: "logs.top",
        title: "Scroll logs to top",
        shortcut: Some("g"),
        footer_label: "Top",
    },
    ActionDef {
        id: "logs.bottom",
        title: "Scroll logs to bottom",
        shortcut: Some("G"),
        footer_label: "Bottom",
    },
    ActionDef {
        id: "outline.expand_selected",
        title: "Expand selected",
        shortcut: Some("Right"),
        footer_label: "Expand",
    },
    ActionDef {
        id: "outline.collapse_selected",
        title: "Collapse selected",
        shortcut: Some("Left"),
        footer_label: "Collapse",
    },
    ActionDef {
        id: "outline.expand_all",
        title: "Expand all outline",
        shortcut: None,
        footer_label: "Expand all",
    },
    ActionDef {
        id: "outline.collapse_all",
        title: "Collapse all outline",
        shortcut: None,
        footer_label: "Collapse all",
    },
    ActionDef {
        id: "help.show",
        title: "Show help",
        shortcut: Some("?"),
        footer_label: "Help",
    },
    ActionDef {
        id: "files.open",
        title: "Open file preview",
        shortcut: Some("Enter"),
        footer_label: "Open",
    },
    ActionDef {
        id: "files.new",
        title: "New file",
        shortcut: Some("n"),
        footer_label: "New",
    },
    ActionDef {
        id: "files.new_folder",
        title: "New folder",
        shortcut: Some("N"),
        footer_label: "Folder",
    },
    ActionDef {
        id: "files.rename",
        title: "Rename selected",
        shortcut: Some("F2"),
        footer_label: "Rename",
    },
    ActionDef {
        id: "files.delete",
        title: "Delete selected",
        shortcut: Some("Del"),
        footer_label: "Delete",
    },
    ActionDef {
        id: "files.edit",
        title: "Edit selected file",
        shortcut: Some("e"),
        footer_label: "Edit",
    },
    ActionDef {
        id: "files.toggle_show_all",
        title: "Toggle Show all files",
        shortcut: Some("a"),
        footer_label: "All",
    },
    ActionDef {
        id: "files.filter",
        title: "Filter files",
        shortcut: Some("/"),
        footer_label: "Filter",
    },
    ActionDef {
        id: "main.toggle_wrap",
        title: "Toggle Main wrap",
        shortcut: Some("w"),
        footer_label: "Wrap",
    },
    ActionDef {
        id: "main.edit",
        title: "Edit current file",
        shortcut: Some("e"),
        footer_label: "Edit",
    },
    ActionDef {
        id: "main.back",
        title: "Back to navigator",
        shortcut: Some("Esc"),
        footer_label: "Back",
    },
    ActionDef {
        id: "view.toggle_edit",
        title: "Toggle edit mode",
        shortcut: Some("Ctrl-E"),
        footer_label: "Edit",
    },
    ActionDef {
        id: "view.toggle_zoom",
        title: "Toggle pane zoom",
        shortcut: Some("z"),
        footer_label: "Zoom",
    },
    ActionDef {
        id: "view.toggle_pane_collapse",
        title: "Collapse or expand focused pane",
        shortcut: Some("h"),
        footer_label: "Fold",
    },
    ActionDef {
        id: "view.toggle_sidebar",
        title: "Collapse or expand sidebar",
        shortcut: None,
        footer_label: "Sidebar",
    },
    ActionDef {
        id: "view.toggle_logs",
        title: "Collapse or expand Logs",
        shortcut: None,
        footer_label: "Logs",
    },
    ActionDef {
        id: "device.run",
        title: "Run on device",
        shortcut: None,
        footer_label: "Run on device",
    },
    ActionDef {
        id: "device.install",
        title: "Install on device",
        shortcut: None,
        footer_label: "Install on device",
    },
    ActionDef {
        id: "device.stop_app",
        title: "Stop app",
        shortcut: None,
        footer_label: "Stop app",
    },
    ActionDef {
        id: "device.change",
        title: "Change device",
        shortcut: None,
        footer_label: "Change device",
    },
    ActionDef {
        id: "device.refresh",
        title: "Refresh device inventory",
        shortcut: None,
        footer_label: "Refresh devices",
    },
    ActionDef {
        id: "device.pair",
        title: "Pair device",
        shortcut: None,
        footer_label: "Pair device",
    },
    ActionDef {
        id: "device.start",
        title: "Start device",
        shortcut: None,
        footer_label: "Start device",
    },
    ActionDef {
        id: "device.stop",
        title: "Stop device",
        shortcut: None,
        footer_label: "Stop device",
    },
    ActionDef {
        id: "device.uninstall",
        title: "Uninstall app from device",
        shortcut: None,
        footer_label: "Uninstall on device",
    },
    ActionDef {
        id: "device.erase",
        title: "Erase device",
        shortcut: None,
        footer_label: "Erase device",
    },
    ActionDef {
        id: "device.delete",
        title: "Delete device",
        shortcut: None,
        footer_label: "Delete device",
    },
];

static FOCUS_FILES_ACTION: ActionDef = ActionDef {
    id: "view.focus_files",
    title: "Focus Files",
    shortcut: None,
    footer_label: "Files",
};

pub(crate) fn all_actions() -> Vec<ActionDef> {
    let mut actions = Vec::with_capacity(TARGET_VERBS.len() + NON_TARGET_ACTIONS.len() + 1);
    actions.extend(TARGET_VERBS.iter().map(|def| ActionDef {
        id: def.action_id,
        title: def.title,
        shortcut: Some(def.shortcut),
        footer_label: def.footer_label,
    }));
    actions.extend_from_slice(NON_TARGET_ACTIONS);
    actions.push(FOCUS_FILES_ACTION);
    actions
}

pub(crate) fn action_def(action_id: &str) -> Option<ActionDef> {
    if let Some(def) = TARGET_VERBS.iter().find(|def| def.action_id == action_id) {
        return Some(ActionDef {
            id: def.action_id,
            title: def.title,
            shortcut: Some(def.shortcut),
            footer_label: def.footer_label,
        });
    }
    if action_id == FOCUS_FILES_ACTION.id {
        return Some(FOCUS_FILES_ACTION);
    }
    NON_TARGET_ACTIONS
        .iter()
        .find(|action| action.id == action_id)
        .copied()
}

pub(crate) fn target_action_verb(action_id: &str) -> Option<&'static str> {
    TARGET_VERBS
        .iter()
        .find(|def| def.action_id == action_id)
        .map(|def| def.verb)
}

/// Return the verb/key for any target action id, including bound custom actions
/// encoded as `target.<custom-key>`.
pub(crate) fn action_verb(action_id: &str) -> Option<&str> {
    target_action_verb(action_id).or_else(|| {
        action_id
            .strip_prefix("target.")
            .filter(|key| !key.is_empty())
    })
}

pub(crate) fn target_unsupported_verb_reason(verb: &str) -> &'static str {
    TARGET_VERBS
        .iter()
        .find(|def| def.verb == verb)
        .map(|def| def.unsupported_reason)
        .unwrap_or("adapter does not support this verb")
}

pub(crate) fn target_action_ids() -> &'static [&'static str] {
    &TARGET_ACTION_IDS
}
