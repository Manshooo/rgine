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
    view::{Actions, Layout},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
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
    Assets(Option<(ObjectId, &'static str)>),
    Console,
}

#[derive(Clone, Copy)]
enum Prompt {
    Component(ObjectId, usize, usize),
    New,
    Open,
    Save,
    Rename(ObjectId),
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
            Prompt::Component(..) => "Edit component property",
            Prompt::New => "Discard changes and create a new level?",
            Prompt::Open if dirty => "Open a level and discard unsaved changes?",
            Prompt::Open => "Open project or scene",
            Prompt::Save => "Save level",
            Prompt::Rename(_) => "Rename node",
            Prompt::EditField { label, .. } => label,
            Prompt::Delete(_) => "Delete this node and its descendants?",
            Prompt::Quit => "Discard unsaved changes and close?",
        }
    }

    pub fn confirm_label(&self) -> &'static str {
        match self.prompt {
            Prompt::New => "New level",
            Prompt::Open => "Open",
            Prompt::Save => "Save",
            Prompt::Rename(_) => "Rename",
            Prompt::EditField { .. } | Prompt::Component(..) => "Apply",
            Prompt::Delete(_) => "Delete",
            Prompt::Quit => "Close",
        }
    }

    pub fn help(&self) -> Option<&'static str> {
        match self.prompt {
            Prompt::EditField { help, .. } => Some(help),
            _ => None,
        }
    }
}

pub(crate) struct Hierarchy<'registry> {
    pub document: Document<'registry>,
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
    pointer: Option<Vec2>,
    control_keys: [bool; 2],
}

impl<'registry> Hierarchy<'registry> {
    pub fn new(document: Document<'registry>) -> Self {
        Self {
            document,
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
            Prompt::Component(id, c, f) => {
                self.document.update_component(id, c, Some((f, entry)))?
            }
            Prompt::New => self.reset(),
            Prompt::Open => {
                self.document.open(Path::new(entry))?;
                self.play = None;
                self.moving = None;
                self.offset = 0;
                self.inspector_offset = 0;
            }
            Prompt::Save => self.document.save(Path::new(entry))?,
            Prompt::Rename(id) => self.document.rename(id, entry)?,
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

    fn act(&mut self, action: Action) -> Result<(), String> {
        self.notice.clear();
        let selected = self.document.selected;
        match action {
            Action::Play => {
                if self.play.take().is_none() {
                    self.play = Some(self.document.project.start(self.document.truth())?);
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
                        .unwrap_or_default();
                    self.prompt(
                        Prompt::EditField {
                            id,
                            name,
                            label: label(field),
                            help: field.editor.tooltip.unwrap_or(field.type_name),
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
        let Some(play) = &mut self.play else {
            return false;
        };
        self.notice = match play.status() {
            Ok(None) => return false,
            Ok(Some(status)) => format!("Play exited with {status}"),
            Err(error) => error.to_string(),
        };
        self.play = None;
        true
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
                        Panel::Console => preview.diagnostics.len(),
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
