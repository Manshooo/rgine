use std::path::{Path, PathBuf};

use engine_asset::AssetGuid;
use engine_platform::{Input, KeyCode, MouseButton, PhysicalKey, ScrollDelta};
use engine_render::canvas::{Rect, Vec2, Viewport};
use engine_scene::ObjectId;

use crate::{
    assets::mesh_field,
    document::Document,
    gizmo::{Gizmo, Handles, Mode},
    inspector::{field_editor, label},
    preview::Preview,
    project::Setting,
    systems::Section,
    view::{Actions, Layout},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Systems,
    Section(Section),
    CreatePrimitive(engine_scene::PrimitiveShape),
    ToggleColliders,
    Setting(Setting),
    Tool(&'static str),
    Place(AssetGuid),
    Override(ObjectId, &'static str),
    SetAudio(ObjectId, Option<AssetGuid>),
    Audition(AssetGuid),
    New,
    Open,
    Save,
    Add,
    Rename,
    Move,
    Root,
    Delete,
    Select(Option<ObjectId>),
    EditField(ObjectId, &'static str),
    Play,
    Component(ObjectId, usize, Option<usize>),
    BrowseAssets,
    RefreshAssets,
    AssignMesh(Option<AssetGuid>),
    Console,
    Gizmo(Mode),
    Undo,
    Redo,
    Cancel,
    Confirm,
}

#[derive(Clone, Copy)]
pub(crate) enum Panel {
    Systems,
    Section(Section),
    Assets(Option<(ObjectId, &'static str)>),
    Console,
}

#[derive(Clone, Copy)]
enum Prompt {
    Setting(Setting),
    Override(ObjectId, &'static str),
    Component(ObjectId, usize, usize),
    New,
    Open,
    Save,
    Rename(ObjectId),
    Package,
    EditField {
        id: ObjectId,
        name: &'static str,
        label: &'static str,
        help: &'static str,
    },
    Delete(ObjectId),
    Quit,
}

pub(crate) struct Dialog {
    prompt: Prompt,
    pub entry: Option<String>,
    pub replace_on_input: bool,
}

impl Dialog {
    pub fn heading(&self, dirty: bool) -> &'static str {
        match self.prompt {
            Prompt::Setting(_) => "Save project launch setting",
            Prompt::Override(_, "position") => "Override prefab root position (x, y, z)",
            Prompt::Override(..) => "Override prefab root name",
            Prompt::Component(..) => "Edit component property",
            Prompt::New => "Discard changes and create a new level?",
            Prompt::Open if dirty => "Open a level and discard unsaved changes?",
            Prompt::Open => "Open project or scene",
            Prompt::Save => "Save level",
            Prompt::Rename(_) => "Rename node",
            Prompt::Package => "Package destination directory",
            Prompt::EditField { label, .. } => label,
            Prompt::Delete(_) => "Delete this node and its descendants?",
            Prompt::Quit => "Discard unsaved changes and close?",
        }
    }

    pub fn confirm_label(&self) -> &'static str {
        match self.prompt {
            Prompt::Setting(_) | Prompt::Override(..) => "Apply",
            Prompt::New => "New level",
            Prompt::Open => "Open",
            Prompt::Save => "Save",
            Prompt::Rename(_) => "Rename",
            Prompt::Package => "Package",
            Prompt::EditField { .. } | Prompt::Component(..) => "Apply",
            Prompt::Delete(_) => "Delete",
            Prompt::Quit => "Close",
        }
    }

    pub fn help(&self) -> Option<&'static str> {
        match self.prompt {
            Prompt::EditField { help, .. } => Some(help),
            Prompt::Override(..) => Some("Apply an empty value to inherit the source field."),
            _ => None,
        }
    }
}

pub(crate) struct Hierarchy<'registry> {
    pub document: Document<'registry>,
    pub preferences: crate::primitive::Preferences,
    pub notice: String,
    pub moving: Option<ObjectId>,
    pub dialog: Option<Dialog>,
    pub offset: usize,
    pub inspector_offset: usize,
    pub panel: Option<Panel>,
    pub panel_offset: usize,
    pub gizmo: Gizmo,
    pub exit: bool,
    pub play: Option<crate::project::Play>,
    pub job: Option<crate::project::Play>,
    pub play_after_build: bool,
    pub log: std::collections::VecDeque<String>,
    last_poll: std::time::Instant,
    pointer: Option<Vec2>,
    control_keys: [bool; 2],
}

impl<'registry> Hierarchy<'registry> {
    pub fn new(document: Document<'registry>) -> Self {
        Self {
            document,
            preferences: crate::primitive::Preferences::load(),
            notice: String::new(),
            moving: None,
            dialog: None,
            offset: 0,
            inspector_offset: 0,
            panel: None,
            panel_offset: 0,
            gizmo: Gizmo::default(),
            exit: false,
            play: None,
            job: None,
            play_after_build: false,
            log: Default::default(),
            last_poll: std::time::Instant::now(),
            pointer: None,
            control_keys: [false; 2],
        }
    }

    pub fn accepts_text(&self) -> bool {
        self.dialog
            .as_ref()
            .is_some_and(|dialog| dialog.entry.is_some())
    }

    fn prompt(&mut self, prompt: Prompt, entry: Option<String>) {
        self.dialog = Some(Dialog {
            prompt,
            entry,
            replace_on_input: true,
        });
        self.notice.clear();
    }

    pub fn close(&mut self) {
        self.gizmo.cancel();
        if self.document.is_dirty() {
            self.prompt(Prompt::Quit, None);
        } else {
            self.exit = true;
        }
    }

    fn confirm(&mut self) -> Result<(), String> {
        let Some(dialog) = &self.dialog else {
            return Ok(());
        };
        let entry = dialog.entry.as_deref().unwrap_or_default();
        match dialog.prompt {
            Prompt::Setting(field) => self.document.save_setting(field, entry)?,
            Prompt::Override(id, field) => self.document.override_prefab(id, field, entry)?,
            Prompt::Component(id, c, f) => {
                self.document.update_component(id, c, Some((f, entry)))?
            }
            Prompt::New => self.reset(),
            Prompt::Open => {
                self.document.open(Path::new(entry))?;
                self.play = None;
                self.job = None;
                self.play_after_build = false;
                self.log.clear();
                self.moving = None;
                self.offset = 0;
                self.inspector_offset = 0;
            }
            Prompt::Save => self.document.save(Path::new(entry))?,
            Prompt::Rename(id) => self.document.rename(id, entry)?,
            Prompt::Package => {
                if entry.trim().is_empty() {
                    return Err("Enter a destination directory".into());
                }
                self.job = Some(self.document.project.package(Path::new(entry))?);
                self.show_panel(Panel::Console);
                self.notice = "Packaging game".into();
                self.record(self.notice.clone());
            }
            Prompt::EditField { id, name, .. } => self.document.edit_field(id, name, entry)?,
            Prompt::Delete(id) => self
                .document
                .delete(id)
                .map_err(|error| error.to_string())?,
            Prompt::Quit => self.exit = true,
        }
        self.dialog = None;
        Ok(())
    }

    fn reset(&mut self) {
        self.play = None;
        self.job = None;
        self.play_after_build = false;
        self.document.reset();
        self.moving = None;
        self.offset = 0;
        self.inspector_offset = 0;
    }

    fn path_text(&self) -> String {
        self.document
            .path()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    fn show_panel(&mut self, panel: Panel) {
        self.panel = Some(panel);
        self.panel_offset = 0;
    }

    pub(crate) fn act(&mut self, action: Action) -> Result<(), String> {
        self.notice.clear();
        let selected = self.document.selected;
        match action {
            Action::ToggleColliders => self.preferences.toggle()?,
            Action::CreatePrimitive(shape) => {
                self.document
                    .add_primitive(shape, self.preferences.colliders)?;
                self.panel = None;
                self.inspector_offset = 0;
            }
            Action::Systems => self.show_panel(Panel::Systems),
            Action::Section(s) => self.show_panel(Panel::Section(s)),
            Action::Place(guid) => {
                self.document.place_prefab(guid)?;
                self.panel = None;
            }
            Action::Override(id, field) => {
                let (resolved, _) = self.document.resolved()?;
                let node = resolved.object(id).ok_or("Missing prefab root")?;
                let value = if field == "position" {
                    crate::project::read::<[f32; 3]>(node, field)?
                        .map(|v| ron::to_string(&v).unwrap())
                        .unwrap_or_else(|| "(0,0,0)".into())
                } else {
                    crate::project::read::<String>(node, field)?.unwrap_or_default()
                };
                self.prompt(Prompt::Override(id, field), Some(value));
            }
            Action::Setting(field) => self.prompt(
                Prompt::Setting(field),
                Some(self.document.project.setting(field)),
            ),
            Action::SetAudio(id, guid) => {
                let value = if let Some(guid) = guid {
                    self.document.assets.wav(guid)?;
                    ron::to_string(&guid).map_err(|e| e.to_string())?
                } else {
                    String::new()
                };
                self.document.edit_field(id, "audio", &value)?;
            }
            Action::Audition(guid) => {
                if self.job.as_ref().is_some_and(|job| job.label != "Audition") {
                    return Err("Another tool is running".into());
                }
                let path = self.document.assets.wav(guid)?;
                self.job = Some(crate::assets::audition(&path)?);
                self.notice = format!("Auditioning {}", path.display());
            }
            Action::Tool("cook") => {
                self.document.refresh_assets();
                let n = self.document.assets.cook(&self.document.project.root)?;
                self.notice = format!("Cooked {n} meshes");
                self.record(self.notice.clone());
            }
            Action::Tool("reload") => {
                let play = self
                    .play
                    .as_ref()
                    .ok_or("Start Play before sending a reload")?;
                if self
                    .document
                    .project
                    .play
                    .as_ref()
                    .is_some_and(|launch| launch.standalone)
                {
                    return Err("Standalone Play loads its own level".into());
                }
                play.reload(&self.document.snapshot()?)?;
                self.notice = "Published reload snapshot to Play".into();
                self.record(self.notice.clone());
            }
            Action::Tool("package") => {
                if self.job.is_some() {
                    return Err("Another tool is running".into());
                }
                self.prompt(Prompt::Package, Some("dist/game".into()));
            }
            Action::Tool(tool) => {
                if self.job.is_some() {
                    return Err("Another tool is running".into());
                }
                self.job = Some(
                    self.document
                        .project
                        .tool(tool, || self.document.snapshot())?,
                );
                self.notice = format!("Started {tool}");
                self.record(self.notice.clone());
                if tool == "build" {
                    self.show_panel(Panel::Console);
                }
            }
            Action::Play => {
                if self.play.take().is_some() {
                    return Ok(());
                }
                if self.document.project.tools.contains_key("build") {
                    self.act(Action::Tool("build"))?;
                    self.play_after_build = true;
                } else {
                    self.start_play()?;
                }
            }
            Action::Component(id, component, None) => {
                self.document.update_component(id, component, None)?
            }
            Action::Component(id, component, Some(field)) => {
                let (name, schema) = self.document.project.component(component)?;
                let (key, default) = schema.iter().nth(field).ok_or("Unknown field")?;
                let values = self.document.component_values(id)?;
                let value = values.get(name).and_then(|v| v.get(key)).unwrap_or(default);
                self.prompt(
                    Prompt::Component(id, component, field),
                    Some(crate::project::display(value)),
                );
            }
            Action::New if self.document.is_dirty() => self.prompt(Prompt::New, None),
            Action::New => self.reset(),
            Action::Open => self.prompt(Prompt::Open, Some(self.path_text())),
            Action::Save => match self.document.path().map(PathBuf::from) {
                Some(path) => self.document.save(&path)?,
                None => self.prompt(Prompt::Save, Some("level.scene.ron".into())),
            },
            Action::Add => self.document.add().map_err(|error| error.to_string())?,
            Action::BrowseAssets => {
                if self.document.assets.revision == 0 {
                    self.document.refresh_assets();
                }
                self.show_panel(Panel::Assets(None));
            }
            Action::RefreshAssets => self.document.refresh_assets(),
            Action::AssignMesh(guid) => {
                if let Some(Panel::Assets(Some((id, name)))) = self.panel {
                    self.document.assign_mesh(id, name, guid)?;
                    self.panel = None;
                }
            }
            Action::Console => self.show_panel(Panel::Console),
            Action::Gizmo(mode) => {
                self.gizmo.mode = (self.gizmo.mode != Some(mode)).then_some(mode)
            }
            Action::Undo | Action::Redo => {
                self.document.history(action == Action::Redo);
                self.moving = None;
            }
            Action::Rename => {
                if let Some(id) = selected.filter(|&id| self.document.can_rename(id)) {
                    self.prompt(Prompt::Rename(id), Some(self.document.name(id)));
                }
            }
            Action::EditField(id, name) => {
                if let Some(field) = self
                    .document
                    .fields(id)
                    .iter()
                    .find(|field| field.name == name)
                    && let Some(editor) = field_editor(self.document.truth().registry(), field)
                {
                    if mesh_field(field) {
                        if self.document.assets.revision == 0 {
                            self.document.refresh_assets();
                        }
                        self.show_panel(Panel::Assets(Some((id, name))));
                        return Ok(());
                    }
                    let value = self
                        .document
                        .truth()
                        .object(id)
                        .and_then(|object| object.property(name))
                        .and_then(|value| (editor.format)(value).ok())
                        .unwrap_or_else(|| {
                            crate::systems::Section::default_input(name)
                                .unwrap_or_default()
                                .into()
                        });
                    self.prompt(
                        Prompt::EditField {
                            id,
                            name,
                            label: label(field),
                            help: if Section::default_input(name).is_some() {
                                "Apply an empty value to remove this setting."
                            } else {
                                field.editor.tooltip.unwrap_or(field.type_name)
                            },
                        },
                        Some(value),
                    );
                }
            }
            Action::Delete => {
                if let Some(id) = selected {
                    self.prompt(Prompt::Delete(id), None);
                }
            }
            Action::Move => self.moving = selected,
            Action::Root => return self.move_to(None),
            Action::Select(parent) if self.moving.is_some() => return self.move_to(parent),
            Action::Select(id) => self.document.selected = id,
            Action::Cancel => {
                if self.dialog.take().is_none()
                    && self.panel.take().is_none()
                    && self.moving.take().is_none()
                {
                    self.document.selected = None;
                }
            }
            Action::Confirm => return self.confirm(),
        }
        Ok(())
    }

    pub fn poll_play(&mut self) -> bool {
        if self.play.is_none() && self.job.is_none()
            || self.last_poll.elapsed() < std::time::Duration::from_millis(100)
        {
            return false;
        }
        self.last_poll = std::time::Instant::now();
        let mut messages = Vec::new();
        let mut start_play = false;
        for (tool, slot) in [(false, &mut self.play), (true, &mut self.job)] {
            let Some(job) = slot else { continue };
            let status = job.status();
            match job.output() {
                Ok(text) => {
                    messages.extend(text.lines().map(|line| format!("{} · {line}", job.label)))
                }
                Err(e) => messages.push(e.to_string()),
            }
            let finished = match &status {
                Ok(None) => continue,
                Ok(Some(status)) => format!("{} exited with {status}", job.label),
                Err(e) => format!("{}: {e}", job.label),
            };
            if tool && self.play_after_build {
                self.play_after_build = false;
                start_play = matches!(status, Ok(Some(status)) if status.success());
            }
            self.notice = finished.clone();
            messages.push(finished);
            *slot = None;
        }
        if start_play {
            self.notice = match self.start_play() {
                Ok(()) => "Started Play".into(),
                Err(error) => error,
            };
            messages.push(self.notice.clone());
        }
        let changed = !messages.is_empty();
        for msg in messages {
            self.record(msg);
        }
        changed
    }

    fn start_play(&mut self) -> Result<(), String> {
        self.play = Some(self.document.project.start(|| self.document.snapshot())?);
        Ok(())
    }

    fn record(&mut self, line: String) {
        if self.log.len() == 128 {
            self.log.pop_front();
        }
        self.log.push_back(line);
    }

    fn move_to(&mut self, parent: Option<ObjectId>) -> Result<(), String> {
        if let Some(id) = self.moving {
            self.document
                .reparent(id, parent)
                .map_err(|error| error.to_string())?;
            self.moving = None;
        }
        Ok(())
    }

    fn apply(&mut self, action: Action) -> bool {
        let selected = self.document.selected;
        if let Err(error) = self.act(action) {
            self.record(error.clone());
            self.notice = error;
        }
        if self.document.selected != selected {
            self.inspector_offset = 0;
        }
        true
    }

    pub fn text(&mut self, text: &str) -> bool {
        let Some(dialog) = &mut self.dialog else {
            return false;
        };
        let Some(entry) = &mut dialog.entry else {
            return false;
        };
        if dialog.replace_on_input {
            entry.clear();
            dialog.replace_on_input = false;
        }
        entry.push_str(text);
        true
    }

    fn key(&mut self, key: KeyCode) -> bool {
        if self.gizmo.preview().is_some() {
            return key == KeyCode::Escape && self.gizmo.cancel();
        }
        if let Some(dialog) = &mut self.dialog {
            return match key {
                KeyCode::Escape => self.apply(Action::Cancel),
                KeyCode::Enter | KeyCode::NumpadEnter => self.apply(Action::Confirm),
                KeyCode::Backspace => {
                    let Some(entry) = dialog.entry.as_mut() else {
                        return false;
                    };
                    if dialog.replace_on_input {
                        entry.clear();
                        dialog.replace_on_input = false;
                    } else {
                        entry.pop();
                    }
                    true
                }
                KeyCode::ArrowRight | KeyCode::End => {
                    dialog.replace_on_input = false;
                    true
                }
                _ => false,
            };
        }
        if self.panel.is_some() {
            return key == KeyCode::Escape && self.apply(Action::Cancel);
        }
        match key {
            KeyCode::Escape => self.apply(Action::Cancel),
            KeyCode::KeyZ if self.control_keys.contains(&true) => self.apply(Action::Undo),
            KeyCode::KeyY if self.control_keys.contains(&true) => self.apply(Action::Redo),
            KeyCode::F2 if self.moving.is_none() => self.apply(Action::Rename),
            KeyCode::Delete if self.moving.is_none() => self.apply(Action::Delete),
            _ => false,
        }
    }

    pub fn input(&mut self, input: Input, viewport: Viewport, preview: &mut Preview) -> bool {
        let scale = viewport.display_scale();
        match input {
            Input::PointerMoved { x, y } => {
                self.pointer = Some(Vec2::new(x as f32, y as f32));
                self.gizmo.move_to(Vec2::new(x as f32, y as f32) / scale)
            }
            Input::Cancelled => {
                self.pointer = None;
                self.control_keys = [false; 2];
                self.gizmo.cancel()
            }
            Input::MouseButton {
                button: MouseButton::Left,
                pressed: true,
            } if self.gizmo.preview().is_none() => {
                let Some(pixel) = self.pointer else {
                    return false;
                };
                let pointer = (pixel.floor() + Vec2::splat(0.5)) / scale;
                let layout = Layout::new(viewport.logical_size());
                let actions = Actions::new(self, &layout);
                if let Some(action) = actions.hit(pointer) {
                    return self.apply(action);
                }
                if self.dialog.is_some() || self.panel.is_some() {
                    return false;
                }
                if contains(layout.scene, pointer)
                    && let Some(region) = viewport.pixel_rect(layout.scene)
                {
                    if self.moving.is_none()
                        && let Some(mode) = self.gizmo.mode
                        && let Some(id) = self.document.selected
                        && self.document.can_transform(id, mode)
                        && preview.update(&self.document, Some(region)).is_none()
                        && let Some(camera) = preview.scene.camera
                        && let Some(pose) = preview.pose(id)
                        && let Some(handles) = Handles::project(camera, region, scale, pose, mode)
                        && self.gizmo.start(id, mode, pose, &handles, pointer)
                    {
                        self.notice.clear();
                        return true;
                    }
                    preview.show_gesture(None);
                    return self.pick(preview, region, pixel, &layout);
                }
                self.moving.is_none()
                    && contains(layout.rows, pointer)
                    && self.apply(Action::Select(None))
            }
            Input::MouseButton {
                button: MouseButton::Left,
                pressed: false,
            } if self.gizmo.preview().is_some() => {
                if let Some((id, mode, values)) = self.gizmo.finish() {
                    let result = ron::to_string(&values)
                        .map_err(|error| error.to_string())
                        .and_then(|value| self.document.edit_field(id, mode.field(), &value));
                    if let Err(error) = result {
                        self.notice = error;
                    }
                }
                true
            }
            Input::Scroll { delta, .. } if self.dialog.is_none() => {
                let layout = Layout::new(viewport.logical_size());
                let Some(point) = self.pointer.map(|point| point / scale) else {
                    return false;
                };
                let rows = match delta {
                    ScrollDelta::Lines(_, y) => (y * 3.0).round() as isize,
                    ScrollDelta::Pixels(_, y) => (y / (26.0 * f64::from(scale))).round() as isize,
                };
                let (offset, max) = if let Some(panel) = self.panel {
                    if !contains(layout.panel, point) {
                        return false;
                    }
                    let count = match panel {
                        Panel::Assets(target) => {
                            self.document.assets.entries(target.is_some()).len()
                        }
                        Panel::Console => preview.diagnostics.len() + self.log.len(),
                        Panel::Section(_) | Panel::Systems => {
                            Actions::panel_rows(self, panel).len()
                        }
                    };
                    (
                        &mut self.panel_offset,
                        count.saturating_sub(layout.visible_panel_rows()),
                    )
                } else if contains(layout.rows, point) {
                    (
                        &mut self.offset,
                        self.document.len().saturating_sub(layout.visible_rows()),
                    )
                } else if contains(layout.inspector, point)
                    && let Some(id) = self.document.selected
                {
                    let count = Actions::inspector_rows(self, id).len();
                    (
                        &mut self.inspector_offset,
                        count.saturating_sub(layout.visible_fields()),
                    )
                } else {
                    return false;
                };
                let next = offset.saturating_add_signed(rows.saturating_neg()).min(max);
                let changed = next != *offset;
                *offset = next;
                changed
            }
            Input::Key {
                key: PhysicalKey::Code(key @ (KeyCode::ControlLeft | KeyCode::ControlRight)),
                pressed,
                ..
            } => {
                self.control_keys[usize::from(key == KeyCode::ControlRight)] = pressed;
                false
            }
            Input::Key {
                key: PhysicalKey::Code(key),
                pressed: true,
                repeat,
            } if !repeat || key == KeyCode::Backspace => self.key(key),
            _ => false,
        }
    }

    fn pick(
        &mut self,
        preview: &mut Preview,
        region: [u32; 4],
        pixel: Vec2,
        layout: &Layout,
    ) -> bool {
        let id = preview.pick(&self.document, region, pixel);
        if self.moving.is_some() {
            return id.is_some() && self.apply(Action::Select(id));
        }
        self.apply(Action::Select(id));
        if let Some(id) = id {
            self.reveal_row(id, layout.visible_rows());
        }
        true
    }

    fn reveal_row(&mut self, id: ObjectId, visible: usize) {
        if visible == 0 {
            return;
        }
        let rows = self.document.hierarchy();
        if let Some(index) = rows.iter().position(|row| row.id == id) {
            let offset = self.offset.min(rows.len().saturating_sub(visible));
            self.offset = offset.clamp((index + 1).saturating_sub(visible), index);
        }
    }
}

pub(crate) fn contains(rect: Rect, point: Vec2) -> bool {
    rect.min.cmple(point).all() && point.cmplt(rect.max).all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        time::{Duration, Instant},
    };

    #[test]
    fn play_waits_for_the_configured_build_and_reports_failure() {
        let registry = crate::document::registry();
        let dir = tempfile::tempdir().unwrap();
        let shell = if cfg!(windows) {
            std::env::var("COMSPEC").unwrap_or_else(|_| "C:\\Windows\\System32\\cmd.exe".into())
        } else {
            "/bin/sh".into()
        };
        for success in [false, true] {
            let project = dir.path().join(success.to_string());
            fs::create_dir(&project).unwrap();
            let manifest = project.join("project.ron");
            let (flag, build, play) = if cfg!(windows) {
                (
                    "/c",
                    if success {
                        "echo fresh>built"
                    } else {
                        "echo compile error & exit /b 7"
                    },
                    "if exist built echo played>played",
                )
            } else {
                (
                    "-c",
                    if success {
                        "echo fresh > built"
                    } else {
                        "echo compile error; exit 7"
                    },
                    "test -f built && echo played > played",
                )
            };
            fs::write(
                &manifest,
                format!(
                    r#"(schema_version: 1, editor: (
                        play: Some((executable: {shell:?}, args: [{flag:?}, {play:?}], standalone: true)),
                        tools: {{"build": (executable: {shell:?}, args: [{flag:?}, {build:?}])}},
                    ))"#
                ),
            )
            .unwrap();
            let mut state = Hierarchy::new(Document::new(&registry));
            state.document.project = crate::project::Project::open(&manifest).unwrap();
            state.act(Action::Play).unwrap();
            assert!(state.play_after_build && state.play.is_none());
            let started = Instant::now();
            while (state.job.is_some() || state.play.is_some())
                && started.elapsed() < Duration::from_secs(10)
            {
                state.poll_play();
                std::thread::sleep(Duration::from_millis(15));
            }
            assert!(state.job.is_none() && state.play.is_none());
            assert_eq!(project.join("played").is_file(), success, "{:?}", state.log);
            if !success {
                assert!(
                    state.log.iter().any(|line| line.contains("compile error")),
                    "{:?}",
                    state.log
                );
                assert_eq!(state.document.project.root, project);
            }
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "plays a short WAV using the Windows desktop audio backend"]
    fn audio_panel_assigns_reopens_and_auditions_clip() {
        let registry = crate::document::registry();
        let dir = tempfile::tempdir().unwrap();
        let assets = dir.path().join("assets");
        fs::create_dir(&assets).unwrap();
        fs::write(
            assets.join("start.wav"),
            include_bytes!("../projects/racer/assets/start.wav"),
        )
        .unwrap();
        let scene = dir.path().join("clip.scene.ron");
        let mut state = Hierarchy::new(Document::new(&registry));
        state.act(Action::Add).unwrap();
        state.document.save(&scene).unwrap();
        let id = state.document.selected.unwrap();
        let panel = Panel::Section(Section::Audio);
        let assign = Actions::panel_rows(&state, panel)[0].1.unwrap();
        state.act(assign).unwrap();
        state.act(Action::Save).unwrap();
        state.document.open(&scene).unwrap();
        assert_eq!(state.document.selected, Some(id));
        let audition = Actions::panel_rows(&state, panel)[0].1.unwrap();
        assert!(matches!(audition, Action::Audition(_)));
        state.act(audition).unwrap();
        let start = Instant::now();
        while state.job.is_some() && start.elapsed() < Duration::from_secs(10) {
            state.poll_play();
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            state.job.is_none() && state.notice.ends_with("exit code: 0"),
            "{:?}",
            state.log
        );
    }
}
