use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum Agent {
    Codex,
    Claude,
    QoderCn,
    Qoder,
    Kimi,
    ZCode,
    Trae,
    Antigravity,
    #[default]
    Shell,
    Cmd,
    Bash,
}
impl Agent {
    pub fn is_shell(self) -> bool {
        matches!(self, Self::Shell | Self::Cmd | Self::Bash)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude Code",
            Self::QoderCn => "Qoder CN",
            Self::Qoder => "Qoder",
            Self::Kimi => "Kimi Code",
            Self::ZCode => "ZCode",
            Self::Trae => "TRAE",
            Self::Antigravity => "Antigravity CLI",
            Self::Shell => "PowerShell",
            Self::Cmd => "CMD",
            Self::Bash => "Git Bash",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum SessionColor {
    Red,
    Blue,
    Green,
    Teal,
    Amber,
    Orange,
    Pink,
    Purple,
}
impl SessionColor {
    pub const ALL: [Self; 6] = [
        Self::Red,
        Self::Green,
        Self::Amber,
        Self::Blue,
        Self::Pink,
        Self::Purple,
    ];
    /// Keep legacy saved IDs readable while presenting the current six-color palette.
    pub fn palette_color(self) -> Self {
        match self {
            Self::Orange => Self::Red,
            Self::Teal => Self::Blue,
            _ => self,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Red | Self::Orange => "红色",
            Self::Blue | Self::Teal => "蓝色",
            Self::Green => "绿色",
            Self::Amber => "黄色",
            Self::Pink => "粉色",
            Self::Purple => "紫色",
        }
    }
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::Red | Self::Orange => [255, 130, 114],
            Self::Green => [180, 250, 114],
            Self::Amber => [254, 253, 194],
            Self::Blue | Self::Teal => [165, 213, 254],
            Self::Pink => [255, 143, 253],
            Self::Purple => [208, 209, 254],
        }
    }
}

#[cfg(test)]
mod color_compatibility_tests {
    use super::SessionColor;

    #[test]
    fn saved_legacy_colors_keep_their_ids_and_highlight_a_current_palette_choice() {
        for (id, expected) in [("orange", SessionColor::Red), ("teal", SessionColor::Blue)] {
            let value: SessionColor = serde_json::from_str(&format!("\"{id}\"")).unwrap();
            assert_eq!(value.palette_color(), expected);
            assert!(SessionColor::ALL.contains(&value.palette_color()));
            assert_eq!(value.rgb(), expected.rgb());
            assert_eq!(serde_json::to_string(&value).unwrap(), format!("\"{id}\""));
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionSpec {
    pub id: String,
    pub name: String,
    pub directory: PathBuf,
    pub agent: Agent,
    pub agent_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<SessionColor>,
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GitDiffLayout {
    #[default]
    SideBySide,
    Inline,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct UiSettings {
    pub sidebar_collapsed: bool,
    pub sidebar_hidden: bool,
    pub sidebar_width: f32,
    pub terminal_font_size: f32,
    pub terminal_font: crate::font_choice::FontChoice,
    pub pasted_image_preview: bool,
    pub git_diff_layout: GitDiffLayout,
    pub git_panel_open: bool,
    pub project_files_open: bool,
    pub ui_scale: f32,
    #[serde(default = "legacy_floating_scale")]
    pub floating_scale: f32,
    pub floating_opacity: f32,
    pub floating_border: bool,
    pub language: crate::i18n::Language,
    pub floating_enabled: bool,
    pub floating_position: Option<[f32; 2]>,
    pub floating_position_pixels: Option<[f32; 2]>,
    pub desktop_shortcut: bool,
}
impl Default for UiSettings {
    fn default() -> Self {
        Self {
            sidebar_collapsed: false,
            sidebar_hidden: false,
            sidebar_width: 238.0,
            terminal_font_size: 14.0,
            terminal_font: crate::font_choice::FontChoice::default(),
            pasted_image_preview: false,
            git_diff_layout: GitDiffLayout::default(),
            git_panel_open: false,
            project_files_open: false,
            ui_scale: 1.0,
            floating_scale: 1.0,
            floating_opacity: 1.0,
            floating_border: true,
            language: crate::i18n::Language::System,
            floating_enabled: false,
            floating_position: None,
            floating_position_pixels: None,
            desktop_shortcut: false,
        }
    }
}
impl UiSettings {
    pub const MIN_SIDEBAR_WIDTH: f32 = 190.0;
    pub const MAX_SIDEBAR_WIDTH: f32 = 420.0;
    pub const MIN_ZOOM: f32 = 0.5;
    pub const MAX_ZOOM: f32 = 2.5;
    pub const MIN_FLOATING_OPACITY: f32 = 0.0;
    pub fn normalize_floating_opacity(value: f32) -> f32 {
        if value.is_finite() {
            value.clamp(Self::MIN_FLOATING_OPACITY, 1.0)
        } else {
            1.0
        }
    }
    pub const MIN_FONT: f32 = 8.0;
    pub const MAX_FONT: f32 = 32.0;
    pub fn normalize(mut self) -> Self {
        if self.project_files_open {
            self.git_panel_open = false;
        }
        self.ui_scale = if self.ui_scale.is_finite() {
            self.ui_scale.clamp(Self::MIN_ZOOM, Self::MAX_ZOOM)
        } else {
            1.0
        };
        self.floating_scale = if self.floating_scale == 0.0 {
            // A missing legacy field inherits the old shared size exactly once.
            self.ui_scale
        } else if self.floating_scale.is_finite() {
            self.floating_scale.clamp(Self::MIN_ZOOM, Self::MAX_ZOOM)
        } else {
            1.0
        };
        self.floating_opacity = Self::normalize_floating_opacity(self.floating_opacity);
        self.sidebar_width = if self.sidebar_width.is_finite() {
            self.sidebar_width
                .clamp(Self::MIN_SIDEBAR_WIDTH, Self::MAX_SIDEBAR_WIDTH)
        } else {
            238.0
        };
        self.terminal_font_size = if self.terminal_font_size.is_finite() {
            self.terminal_font_size
                .clamp(Self::MIN_FONT, Self::MAX_FONT)
        } else {
            14.0
        };
        self.floating_position = self
            .floating_position
            .filter(|p| p.iter().all(|v| v.is_finite()));
        self.floating_position_pixels = self
            .floating_position_pixels
            .filter(|p| p.iter().all(|v| v.is_finite()));
        self
    }
}

fn legacy_floating_scale() -> f32 {
    0.0
}

/// Move ownership, never clone/restart the live terminal or its Job Object.
pub fn reorder<T>(items: &mut Vec<T>, source: usize, target: usize, after: bool) -> bool {
    if source >= items.len() || target >= items.len() || source == target {
        return false;
    }
    let insertion = target + usize::from(after);
    let destination = insertion - usize::from(source < insertion);
    if source == destination {
        return false;
    }
    let item = items.remove(source);
    items.insert(destination, item);
    true
}

/// Only navigation metadata; member order follows the workspace session order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionGroup {
    pub id: String,
    pub name: String,
    pub members: Vec<String>,
}

pub fn session_group<'a>(groups: &'a [SessionGroup], session: &str) -> Option<&'a SessionGroup> {
    groups
        .iter()
        .find(|g| g.members.iter().any(|id| id == session))
}

/// A session belongs to at most one group. Removing the last member removes its group.
pub fn assign_group(groups: &mut Vec<SessionGroup>, session: &str, target: Option<&str>) -> bool {
    if target.is_some_and(|id| !groups.iter().any(|g| g.id == id))
        || session_group(groups, session).map(|g| g.id.as_str()) == target
    {
        return false;
    }
    for group in groups.iter_mut() {
        group.members.retain(|id| id != session);
        if Some(group.id.as_str()) == target {
            group.members.push(session.into());
        }
    }
    groups.retain(|g| !g.members.is_empty());
    true
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectPanel {
    #[default]
    Closed,
    Files,
    Git,
}
impl ProjectPanel {
    pub fn from_settings(ui: UiSettings) -> Self {
        if ui.project_files_open {
            Self::Files
        } else if ui.git_panel_open {
            Self::Git
        } else {
            Self::Closed
        }
    }
    pub fn apply(self, ui: &mut UiSettings) {
        ui.project_files_open = self == Self::Files;
        ui.git_panel_open = self == Self::Git;
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum SessionAvatar {
    Sprout,
    Sunny,
    Bubble,
    Mochi,
    Star,
    Ember,
    Custom(uuid::Uuid),
    #[default]
    Agent,
}

impl From<String> for SessionAvatar {
    fn from(value: String) -> Self {
        match value.as_str() {
            "sprout" => Self::Sprout,
            "sunny" => Self::Sunny,
            "bubble" => Self::Bubble,
            "mochi" => Self::Mochi,
            "star" => Self::Star,
            "ember" => Self::Ember,
            other => other
                .strip_prefix("custom:")
                .and_then(|id| uuid::Uuid::parse_str(id).ok())
                .map_or(Self::Agent, Self::Custom),
        }
    }
}

impl From<SessionAvatar> for String {
    fn from(avatar: SessionAvatar) -> Self {
        match avatar {
            SessionAvatar::Sprout => "sprout",
            SessionAvatar::Sunny => "sunny",
            SessionAvatar::Bubble => "bubble",
            SessionAvatar::Mochi => "mochi",
            SessionAvatar::Star => "star",
            SessionAvatar::Ember => "ember",
            SessionAvatar::Agent => "agent",
            SessionAvatar::Custom(id) => return format!("custom:{id}"),
        }
        .into()
    }
}

impl SessionAvatar {
    pub const COMPANIONS: [Self; 6] = [
        Self::Sprout,
        Self::Sunny,
        Self::Bubble,
        Self::Mochi,
        Self::Star,
        Self::Ember,
    ];
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Workspace {
    #[serde(default)]
    pub sessions: Vec<SessionSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<SessionGroup>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub session_panels: std::collections::BTreeMap<String, ProjectPanel>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub session_avatars: std::collections::BTreeMap<String, SessionAvatar>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub unnamed_sessions: std::collections::BTreeSet<String>,
    pub active: Option<String>,
    #[serde(default)]
    pub last_directory: Option<PathBuf>,
    #[serde(default)]
    pub ui: UiSettings,
}

pub fn data_directory() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("ai-terminal")
}
pub fn load(path: &Path) -> Result<Workspace, String> {
    if !path.exists() {
        return Ok(Workspace::default());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut workspace: Workspace =
        serde_json::from_slice(&bytes).map_err(|e| format!("无法读取会话记录：{e}"))?;
    let mut ids = std::collections::HashSet::new();
    let mut members = std::collections::HashSet::new();
    workspace.groups.retain_mut(|group| {
        group.name = group.name.trim().to_owned();
        if group.id.is_empty() || group.name.is_empty() || !ids.insert(group.id.clone()) {
            return false;
        }
        group.members.retain(|id| {
            workspace.sessions.iter().any(|s| s.id == *id) && members.insert(id.clone())
        });
        !group.members.is_empty()
    });
    workspace
        .session_panels
        .retain(|id, _| workspace.sessions.iter().any(|s| &s.id == id));
    workspace.session_avatars.retain(|id, avatar| {
        workspace.sessions.iter().any(|s| &s.id == id)
            && match avatar {
                SessionAvatar::Agent => false,
                SessionAvatar::Custom(key) => {
                    !crate::custom_avatar::missing(path.parent().unwrap_or(Path::new(".")), *key)
                }
                _ => true,
            }
    });
    workspace
        .unnamed_sessions
        .retain(|id| workspace.sessions.iter().any(|s| &s.id == id));
    if let Some(id) = &workspace.active
        && workspace.sessions.iter().any(|s| &s.id == id)
    {
        workspace
            .session_panels
            .entry(id.clone())
            .or_insert_with(|| ProjectPanel::from_settings(workspace.ui));
    }
    Ok(workspace)
}
pub fn save(path: &Path, workspace: &Workspace) -> Result<(), String> {
    let parent = path.parent().ok_or("无效的保存路径")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(&mut file, workspace).map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    file.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn atomic_workspace_replace_keeps_restore_id_and_unicode_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sessions.json");
        let mut w = Workspace::default();
        save(&path, &w).unwrap();
        w.sessions.push(SessionSpec {
            id: "one".into(),
            name: "中文项目".into(),
            directory: PathBuf::from("C:/项目/with space"),
            agent: Agent::Claude,
            agent_session_id: Some("actual-agent-id".into()),
            color: None,
        });
        save(&path, &w).unwrap();
        let read = load(&path).unwrap();
        assert_eq!(
            read.sessions[0].agent_session_id.as_deref(),
            Some("actual-agent-id")
        );
        assert_eq!(read.sessions[0].name, "中文项目");
    }
    #[test]
    fn legacy_html_switch_is_ignored_without_losing_other_preferences() {
        for old in [true, false] {
            let prefs: UiSettings = serde_json::from_value(serde_json::json!({
                "html_network_access": old, "pasted_image_preview": true
            }))
            .unwrap();
            assert!(prefs.pasted_image_preview);
            assert!(
                serde_json::to_value(prefs)
                    .unwrap()
                    .get("html_network_access")
                    .is_none()
            );
        }
    }

    #[test]
    fn old_workspace_keeps_sessions_and_defaults_new_preferences() {
        let old = r#"{"sessions":[],"active":null}"#;
        let workspace: Workspace = serde_json::from_str(old).unwrap();
        assert_eq!(workspace.ui, UiSettings::default());
        assert_eq!(workspace.last_directory, None);
        let mut workspace = workspace;
        workspace.ui.sidebar_collapsed = true;
        assert_eq!(workspace.ui.git_diff_layout, GitDiffLayout::SideBySide);
        workspace.ui.git_diff_layout = GitDiffLayout::Inline;
        workspace.ui.pasted_image_preview = true;
        workspace.ui.terminal_font_size = 18.0;
        let read: Workspace =
            serde_json::from_slice(&serde_json::to_vec(&workspace).unwrap()).unwrap();
        assert_eq!(read.ui, workspace.ui);
        assert_eq!(
            UiSettings {
                terminal_font_size: 999.0,
                sidebar_width: 0.0,
                ..Default::default()
            }
            .normalize()
            .terminal_font_size,
            32.0
        );
    }
    #[test]
    fn moving_rows_preserves_identity_and_handles_both_directions() {
        let mut rows = vec!["a", "b", "c", "d"];
        assert!(reorder(&mut rows, 0, 2, true));
        assert_eq!(rows, ["b", "c", "a", "d"]);
        assert!(reorder(&mut rows, 3, 0, false));
        assert_eq!(rows, ["d", "b", "c", "a"]);
        assert!(!reorder(&mut rows, 0, 1, false));
        assert!(!reorder(&mut rows, 99, 0, false));
    }

    #[test]
    fn avatar_choices_roundtrip_and_unknown_choices_use_the_agent_icon() {
        let mut old: Workspace = serde_json::from_str(r#"{"sessions":[]}"#).unwrap();
        assert!(old.session_avatars.is_empty());
        for (index, avatar) in SessionAvatar::COMPANIONS.into_iter().enumerate() {
            old.session_avatars.insert(index.to_string(), avatar);
        }
        let json = serde_json::to_string(&old).unwrap();
        let loaded: Workspace = serde_json::from_str(&json).unwrap();
        assert_eq!(old.session_avatars, loaded.session_avatars);
        assert_eq!(
            serde_json::from_str::<SessionAvatar>(r#""future_avatar""#).unwrap(),
            SessionAvatar::Agent
        );
    }

    #[test]
    fn per_session_colors_roundtrip_and_old_sessions_default_to_uncolored() {
        let old = r#"{"sessions":[{"id":"one","name":"项目 👋🏽","directory":"C:/project","agent":"Shell","agent_session_id":null}],"active":"one"}"#;
        let mut workspace: Workspace = serde_json::from_str(old).unwrap();
        assert_eq!(workspace.sessions[0].color, None);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sessions.json");
        workspace.sessions[0].color = Some(SessionColor::Purple);
        save(&path, &workspace).unwrap();
        let read = load(&path).unwrap();
        assert_eq!(read.sessions[0].color, Some(SessionColor::Purple));
        assert_eq!(read.sessions[0].name, "项目 👋🏽");
        workspace.sessions[0].color = None;
        save(&path, &workspace).unwrap();
        assert_eq!(load(&path).unwrap().sessions[0].color, None);
    }
    #[test]
    fn malformed_workspace_is_reported_instead_of_silently_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sessions.json");
        std::fs::write(&path, b"{").unwrap();
        assert!(load(&path).is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"{");
    }
}

/// Prefer the active terminal's latest directory, then the saved last directory.
pub fn default_directory(active: Option<&Path>, last: Option<&Path>) -> PathBuf {
    active
        .into_iter()
        .chain(last)
        .filter(|path| path.is_dir())
        .map(Path::to_path_buf)
        .chain(
            std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .filter(|p| p.is_dir()),
        )
        .chain(std::env::current_dir().ok())
        .next()
        .unwrap_or_else(std::env::temp_dir)
}

#[cfg(test)]
mod directory_tests {
    use super::*;
    #[test]
    fn defaults_prefer_active_cwd_then_saved_last_directory() {
        let root = tempfile::tempdir().unwrap();
        let active = root.path().join("active");
        let last = root.path().join("last");
        std::fs::create_dir(&active).unwrap();
        std::fs::create_dir(&last).unwrap();
        assert_eq!(default_directory(Some(&active), Some(&last)), active);
        assert_eq!(
            default_directory(Some(&root.path().join("deleted")), Some(&last)),
            last
        );
        let path = root.path().join("workspace.json");
        let workspace = Workspace {
            last_directory: Some(last.clone()),
            ..Default::default()
        };
        save(&path, &workspace).unwrap();
        assert_eq!(load(&path).unwrap().last_directory, Some(last));
    }
}
