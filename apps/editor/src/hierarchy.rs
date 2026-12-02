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
    BrowseAssets,
    RefreshAssets,
    AssignMesh(Option<AssetGuid>),
    Console,
    Gizmo(Mode),
    Undo,
    Redo,
    Play,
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
            Prompt::New => "Discard changes and create a new level?",
            Prompt::Open if dirty => "Open a level and discard unsaved changes?",
            Prompt::Open => "Open level",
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
            Prompt::EditField { .. } => "Apply",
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
    pub play_requested: bool,
    pub exit: bool,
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
            play_requested: false,
            exit: false,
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
            Prompt::New => self.reset(),
            Prompt::Open => {
                self.document.open(Path::new(entry))?;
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
            Action::Play => {
                self.moving = None;
                self.control_keys = [false; 2];
                self.play_requested = true;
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
                    (
                        &mut self.inspector_offset,
                        self.document
                            .fields(id)
                            .len()
                            .saturating_sub(layout.visible_fields()),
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

    fn click(state: &mut Hierarchy<'_>, preview: &mut Preview, x: f64, y: f64) -> bool {
        click_pixel(
            state,
            preview,
            Viewport::new([1920, 1260], 2.0).unwrap(),
            x * 2.0,
            y * 2.0,
        )
    }

    fn click_pixel(
        state: &mut Hierarchy<'_>,
        preview: &mut Preview,
        viewport: Viewport,
        x: f64,
        y: f64,
    ) -> bool {
        state.input(Input::PointerMoved { x, y }, viewport, preview);
        state.input(
            Input::MouseButton {
                button: MouseButton::Left,
                pressed: true,
            },
            viewport,
            preview,
        )
    }

    #[test]
    fn hierarchy_controls_surface_cycle_errors_and_reopen_the_saved_level() {
        let registry = crate::document::registry();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("test.scene.ron");
        let mut state = Hierarchy::new(Document::new(&registry));
        let mut preview = Preview::new();

        assert!(click(&mut state, &mut preview, 35.0, 115.0)); // Add root
        let root = state.document.selected.unwrap();
        assert!(state.key(KeyCode::F2));
        assert!(state.text("Старт"));
        assert!(state.key(KeyCode::Enter));
        assert!(click(&mut state, &mut preview, 35.0, 115.0)); // Add child
        let child = state.document.selected.unwrap();

        assert!(click(&mut state, &mut preview, 38.0, 155.0)); // Select root
        assert!(click(&mut state, &mut preview, 200.0, 115.0)); // Move
        assert!(click(&mut state, &mut preview, 38.0, 181.0)); // Attempt to parent root under its child
        assert!(state.notice.contains("would create a cycle"));
        assert_eq!(state.moving, Some(root));
        assert_eq!(state.document.hierarchy()[1].depth, 1);
        assert!(state.key(KeyCode::Escape));
        assert_eq!(state.document.selected, Some(root));

        assert!(click(&mut state, &mut preview, 385.0, 52.0)); // Save
        assert!(state.accepts_text());
        assert!(state.text(&path.to_string_lossy()));
        assert!(state.key(KeyCode::Enter));
        assert!(state.notice.is_empty(), "{}", state.notice);
        assert!(!state.document.is_dirty());
        assert!(click(&mut state, &mut preview, 244.0, 52.0)); // Open
        assert!(state.key(KeyCode::Enter)); // Reopen the current path
        assert!(state.notice.is_empty(), "{}", state.notice);
        assert_eq!(state.document.selected, Some(root));
        assert_eq!(state.document.name(root), "Старт");
        assert_eq!(state.document.hierarchy()[1].id, child);
    }

    #[test]
    fn assigns_a_mesh_by_guid_and_repairs_a_missing_reference() {
        let registry = crate::document::registry();
        let directory = tempfile::tempdir().unwrap();
        let scene_path = directory.path().join("props.scene.ron");
        let assets = directory.path().join("assets");
        std::fs::create_dir(&assets).unwrap();
        let mesh_path = assets.join("marker.gltf");
        let source = include_bytes!("../../../crates/asset/tests/fixtures/marker.gltf");
        std::fs::write(&mesh_path, source).unwrap();
        std::fs::write(
            assets.join("marker.bin"),
            include_bytes!("../../../crates/asset/tests/fixtures/marker.bin"),
        )
        .unwrap();
        std::fs::write(assets.join("notes.txt"), "Incompatible with a mesh field").unwrap();

        let mut state = Hierarchy::new(Document::new(&registry));
        state.document.add().unwrap();
        let id = state.document.selected.unwrap();
        state.document.rename(id, "Marker").unwrap();
        state.document.save(&scene_path).unwrap();
        let guid = state.document.assets.entries(true)[0].0;
        assert_eq!(state.document.assets.entries(false).len(), 3);
        assert_eq!(state.document.assets.entries(true).len(), 1);
        let incompatible = state.document.assets.entries(false)[2].0;
        assert!(
            state
                .document
                .assign_mesh(id, "mesh", Some(incompatible))
                .is_err()
        );

        let layout = Layout::new(Vec2::new(960.0, 630.0));
        let mut preview = Preview::new();
        assert!(click(
            &mut state,
            &mut preview,
            f64::from(layout.inspector.min.x + 12.0),
            f64::from(layout.inspector.min.y + 62.0),
        ));
        assert!(matches!(
            state.panel,
            Some(Panel::Assets(Some((_, "mesh"))))
        ));
        assert!(click(&mut state, &mut preview, 45.0, 160.0));
        assert!(state.panel.is_none());
        state.document.save(&scene_path).unwrap();
        state.document.open(&scene_path).unwrap();
        let saved = state
            .document
            .truth()
            .object(id)
            .unwrap()
            .property("mesh")
            .unwrap();
        assert_eq!(saved.read::<crate::assets::MeshAsset>().unwrap().0, guid);

        let region = Some([200, 140, 600, 400]);
        assert_eq!(preview.update(&state.document, region), None);
        assert!(!preview.scene.objects.is_empty());
        std::fs::remove_file(&mesh_path).unwrap();
        state.document.refresh_assets();
        for _ in 0..2 {
            assert_eq!(preview.update(&state.document, region), None);
            assert!(preview.scene.objects.is_empty());
            assert_eq!(preview.diagnostics.len(), 1);
            assert_eq!(preview.diagnostics[0].0, id);
            assert!(preview.diagnostics[0].1.contains(&format!("mesh {guid}")));
        }
        std::fs::write(&mesh_path, source).unwrap();
        state.document.refresh_assets();
        assert_eq!(preview.update(&state.document, region), None);
        assert!(preview.diagnostics.is_empty());
        assert!(!preview.scene.objects.is_empty());
    }

    #[test]
    fn gizmo_gestures_and_hierarchy_edits_share_the_truth_history() {
        let registry = crate::document::registry();
        let mut state = Hierarchy::new(Document::new(&registry));
        let mut preview = Preview::new();
        let viewport = Viewport::new([960, 630], 1.0).unwrap();
        let layout = Layout::new(viewport.logical_size());
        let region = viewport.pixel_rect(layout.scene).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("transformed.scene.ron");
        state.document.add().unwrap();
        let root = state.document.selected.unwrap();
        let baseline = state.document.truth().to_ron().unwrap();
        let mut expected = Vec::new();
        for mode in [Mode::Translate, Mode::Rotate, Mode::Scale, Mode::Translate] {
            state.gizmo.mode = Some(mode);
            assert_eq!(preview.update(&state.document, Some(region)), None);
            let original = preview.pose(root).unwrap();
            let (start, end) =
                Handles::project(preview.scene.camera.unwrap(), region, 1.0, original, mode)
                    .unwrap()
                    .test_drag_points();
            let count = state.document.truth().journal().len();
            assert!(click_pixel(
                &mut state,
                &mut preview,
                viewport,
                start.x.into(),
                start.y.into()
            ));
            for position in [start.lerp(end, 0.5), end] {
                assert!(state.input(
                    Input::PointerMoved {
                        x: position.x.into(),
                        y: position.y.into()
                    },
                    viewport,
                    &mut preview
                ));
                preview.show_gesture(state.gizmo.preview());
                assert_ne!(preview.scene.objects[0].transform, original.matrix());
                assert_eq!(state.document.truth().journal().len(), count);
            }
            if expected.len() == 3 {
                assert!(state.key(KeyCode::Escape));
                preview.show_gesture(state.gizmo.preview());
                assert_eq!(preview.scene.objects[0].transform, original.matrix());
                assert_eq!(state.document.truth().journal().len(), count);
            } else {
                assert!(state.input(
                    Input::MouseButton {
                        button: MouseButton::Left,
                        pressed: false
                    },
                    viewport,
                    &mut preview
                ));
                assert!(state.notice.is_empty(), "{}", state.notice);
                assert_eq!(state.document.truth().journal().len(), count + 1);
                expected.push(state.document.truth().to_ron().unwrap());
            }
        }
        state.document.add().unwrap();
        let child = state.document.selected.unwrap();
        state.document.rename(child, "Checkpoint").unwrap();
        state.document.reparent(child, None).unwrap();
        state.document.delete(child).unwrap();
        let saved = state.document.truth().to_ron().unwrap();
        state.document.save(&path).unwrap();
        for _ in 0..4 {
            assert!(state.apply(Action::Undo));
        }
        assert_eq!(state.document.truth().to_ron().unwrap(), expected[2]);
        for _ in 0..3 {
            assert!(state.apply(Action::Undo));
        }
        assert_eq!(state.document.truth().to_ron().unwrap(), baseline);
        for _ in 0..7 {
            assert!(state.apply(Action::Redo));
        }
        assert_eq!(state.document.truth().to_ron().unwrap(), saved);
        assert!(!state.document.is_dirty());
        assert!(state.apply(Action::Undo));
        state.document.rename(child, "New branch").unwrap();
        assert!(!state.document.truth().can_redo());
        assert!(
            state.document.is_dirty(),
            "same journal length on a different branch"
        );
        state.document.open(&path).unwrap();
        assert_eq!(state.document.truth().to_ron().unwrap(), saved);
        assert_eq!(preview.update(&state.document, Some(region)), None);
        assert_ne!(
            preview.pose(root).unwrap().rotation,
            engine_core::glam::Vec3::ZERO
        );
        assert_ne!(
            preview.pose(root).unwrap().scale,
            engine_core::glam::Vec3::ONE
        );
    }

    #[test]
    fn inspector_uses_registered_fields_and_preserves_rejected_values() {
        use engine_core::Reflect;
        use engine_scene::{Change, SceneTypeName, Truth};
        use serde::{Deserialize, Serialize};

        #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
        enum Mode {
            Idle,
            Ready,
        }

        #[allow(dead_code)]
        #[derive(Reflect)]
        struct Fixture {
            #[reflect(display_name = "Pickup count", range = 0..=10)]
            count: u32,
            mode: Mode,
        }

        let mut registry = crate::document::registry();
        registry
            .register_reflect::<Fixture>()
            .insert_metadata(SceneTypeName("fixture.pickup"));
        crate::inspector::register_ron::<Mode>(&mut registry, |_| Ok(()));
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("inspector.scene.ron");
        let mut fixture = Truth::new(&registry);
        let id = ObjectId::from_u128(1);
        fixture.create::<Fixture>(id, None).unwrap();
        fixture.set_property(id, "count", &2u32).unwrap();
        std::fs::write(&path, fixture.to_ron().unwrap()).unwrap();
        let mut state = Hierarchy::new(Document::new(&registry));
        let mut preview = Preview::new();
        state.document.open(&path).unwrap();
        assert!(click(&mut state, &mut preview, 32.0, 155.0)); // Select the fixture.

        let layout = Layout::new(Vec2::new(960.0, 630.0));
        let x = f64::from(layout.inspector.min.x + 12.0);
        let y = f64::from(layout.inspector.min.y + 10.0);
        assert!(click(&mut state, &mut preview, x, y));
        assert_eq!(
            state.dialog.as_ref().unwrap().heading(false),
            "Pickup count"
        );
        assert_eq!(state.dialog.as_ref().unwrap().entry.as_deref(), Some("2"));
        let revision = state.document.revision();
        assert!(state.text("11"));
        assert!(state.key(KeyCode::Enter));
        assert!(state.notice.contains("0 to 10"));
        assert!(state.dialog.is_some());
        assert!(!state.document.is_dirty());
        assert_eq!(state.document.revision(), revision);
        assert_eq!(
            state
                .document
                .truth()
                .object(id)
                .unwrap()
                .property("count")
                .unwrap()
                .read::<u32>()
                .unwrap(),
            2
        );
        assert!(state.key(KeyCode::Escape));

        assert!(click(&mut state, &mut preview, x, y + 26.0));
        assert!(state.text("Ready"));
        assert!(state.key(KeyCode::Enter));
        assert!(state.notice.is_empty());
        assert_eq!(state.document.selected, Some(id));
        let history = state.document.truth().journal();
        assert_eq!(history.len(), 1);
        assert!(matches!(
            history[0].change,
            Change::Property { name: "mode", .. }
        ));
        state.document.save(&path).unwrap();
        state.document.open(&path).unwrap();
        assert_eq!(
            state
                .document
                .truth()
                .object(id)
                .unwrap()
                .property("mode")
                .unwrap()
                .read::<Mode>()
                .unwrap(),
            Mode::Ready
        );
    }

    #[test]
    #[ignore = "run directly to measure the inspector latency budget"]
    fn inspector_viewport_latency() {
        use engine_core::glam::Vec3;
        use std::time::{Duration, Instant};

        let registry = crate::document::registry();
        let mut state = Hierarchy::new(Document::new(&registry));
        for _ in 0..64 {
            state.document.selected = None;
            state.document.add().unwrap();
        }
        let id = state.document.selected.unwrap();
        let index = state
            .document
            .truth()
            .objects()
            .position(|(candidate, _)| candidate == id)
            .unwrap();
        let viewport = Viewport::new([960, 630], 1.0).unwrap();
        let layout = Layout::new(viewport.logical_size());
        let region = viewport.pixel_rect(layout.scene);
        let mut preview = Preview::new();
        assert_eq!(preview.update(&state.document, region), None);

        let mut samples = [Duration::ZERO; 32];
        for (iteration, sample) in samples.iter_mut().enumerate() {
            let position = 16 + iteration;
            assert!(click_pixel(
                &mut state,
                &mut preview,
                viewport,
                f64::from(layout.inspector.min.x + 12.0),
                f64::from(layout.inspector.min.y + 35.0),
            ));
            assert!(state.text(&format!("({position}, 2, 0)")));
            let start = Instant::now();
            assert!(state.input(
                Input::Key {
                    key: PhysicalKey::Code(KeyCode::Enter),
                    pressed: true,
                    repeat: false
                },
                viewport,
                &mut preview,
            ));
            assert_eq!(preview.update(&state.document, region), None);
            *sample = start.elapsed();
            assert!(state.notice.is_empty(), "{}", state.notice);
            assert_eq!(preview.scene.objects.len(), 64);
            assert_eq!(
                preview.scene.objects[index].transform.w_axis.truncate(),
                Vec3::new(position as f32, 2.0, 0.0)
            );
        }
        samples.sort_unstable();
        let p95 = samples[30];
        println!("inspector acceptance to viewport scene update (64 nodes, 32 edits): p95 {p95:?}");
        assert!(
            p95 < Duration::from_millis(16),
            "inspector p95 exceeded 16 ms"
        );
    }

    #[test]
    fn viewport_pick_reveals_the_row_and_hierarchy_selection_updates_the_cube() {
        let registry = crate::document::registry();
        let mut state = Hierarchy::new(Document::new(&registry));
        state.document.add().unwrap();
        let root = state.document.selected.unwrap();
        state.document.add().unwrap();
        let child = state.document.selected.unwrap();
        state.document.selected = None;

        let viewport = Viewport::new([1920, 500], 2.0).unwrap();
        let layout = Layout::new(viewport.logical_size());
        assert_eq!(layout.visible_rows(), 1);
        let region @ [x, y, width, height] = viewport.pixel_rect(layout.scene).unwrap();
        let mut preview = Preview::new();
        assert_eq!(preview.update(&state.document, Some(region)), None);
        let child_index = usize::from(child > root);
        let child_object = preview.scene.objects[child_index];
        let clip = preview
            .scene
            .camera
            .unwrap()
            .clip_from_world([width, height])
            .unwrap();
        let ndc = clip.project_point3(child_object.transform.w_axis.truncate());
        let pixel = [
            f64::from(x) + f64::from(ndc.x + 1.0) * 0.5 * f64::from(width),
            f64::from(y) + f64::from(1.0 - ndc.y) * 0.5 * f64::from(height),
        ];

        assert!(click_pixel(
            &mut state,
            &mut preview,
            viewport,
            pixel[0],
            pixel[1]
        ));
        assert_eq!(state.document.selected, Some(child));
        assert_eq!(state.offset, 1);
        assert!(
            Actions::new(&state, &layout).hit(layout.rows.min + Vec2::ONE)
                == Some(Action::Select(Some(child)))
        );
        assert_eq!(preview.update(&state.document, Some(region)), None);
        let selected_color = preview.scene.objects[child_index].color;
        assert_ne!(selected_color, child_object.color);

        assert!(click_pixel(
            &mut state,
            &mut preview,
            viewport,
            f64::from(x),
            f64::from(y)
        ));
        assert_eq!(state.document.selected, None);
        assert_eq!(preview.update(&state.document, Some(region)), None);
        assert_eq!(preview.scene.objects[child_index].color, child_object.color);

        state.offset = 0;
        assert!(click_pixel(&mut state, &mut preview, viewport, 76.0, 310.0));
        assert_eq!(state.document.selected, Some(root));
        assert_eq!(preview.update(&state.document, Some(region)), None);
        assert_eq!(preview.scene.objects[1 - child_index].color, selected_color);

        assert!(state.key(KeyCode::Delete));
        assert!(!click_pixel(
            &mut state,
            &mut preview,
            viewport,
            pixel[0],
            pixel[1]
        ));
        assert_eq!(state.document.selected, Some(root));
        assert!(state.key(KeyCode::Enter));
        assert_eq!(state.document.selected, None);
        assert_eq!(preview.update(&state.document, Some(region)), None);
        assert!(preview.scene.objects.is_empty());
    }
}
