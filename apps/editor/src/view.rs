use std::error::Error;

use engine_render::{
    canvas::{Affine2, Canvas, Rect, Vec2, Viewport},
    resources::ResourceTable,
};
use engine_ui::{
    Typography,
    text::{
        FontBook,
        canvas::{GlyphAtlas, GlyphFrame},
    },
};

use crate::{
    gizmo::{Handles, Mode},
    hierarchy::{Action, Hierarchy, Panel, contains},
    inspector::{field_editor, label},
    preview::Preview,
    project::Setting,
    systems::{AudioClip, Section},
};

const TEXT: [f32; 4] = [0.82, 0.88, 0.94, 1.0];
const MUTED: [f32; 4] = [0.45, 0.54, 0.66, 1.0];
const PANEL: [f32; 4] = [0.034, 0.046, 0.066, 1.0];
const BUTTON: [f32; 4] = [0.067, 0.093, 0.13, 1.0];
const ACTIVE: [f32; 4] = [0.031, 0.20, 0.27, 1.0];
const ERROR: [f32; 4] = [1.0, 0.46, 0.22, 1.0];
const ROW_HEIGHT: f32 = 26.0;
const PANEL_ROW_HEIGHT: f32 = 45.0;

pub(crate) struct Layout {
    size: Vec2,
    pub rows: Rect,
    pub scene: Rect,
    pub inspector: Rect,
    pub panel: Rect,
    dialog: Rect,
}

impl Layout {
    pub fn new(size: Vec2) -> Self {
        let width = (size.x - 32.0).max(0.0);
        let height = (size.y - 208.0).max(0.0);
        let dialog_width = width.min(580.0);
        let (rows, scene, inspector) = if size.x >= 860.0 {
            let sidebar = (width * 0.38).min(340.0);
            let inspector = (width * 0.25).min(280.0);
            (
                rect(16.0, 146.0, sidebar, height),
                rect(
                    32.0 + sidebar,
                    146.0,
                    width - sidebar - inspector - 32.0,
                    height,
                ),
                rect(16.0 + width - inspector, 146.0, inspector, height),
            )
        } else {
            let content = (height - 64.0).max(0.0);
            let rows_height = (content * 0.25).min(156.0);
            let inspector_height = (content * 0.30).min(156.0);
            let scene_height = content - rows_height - inspector_height;
            (
                rect(16.0, 146.0, width, rows_height),
                rect(16.0, 178.0 + rows_height, width, scene_height),
                rect(
                    16.0,
                    210.0 + rows_height + scene_height,
                    width,
                    inspector_height,
                ),
            )
        };
        Self {
            size,
            rows,
            scene,
            inspector,
            panel: rect(16.0, 79.0, width, (size.y - 121.0).max(0.0)),
            dialog: rect(
                (size.x - dialog_width) * 0.5,
                (size.y * 0.24).min(150.0),
                dialog_width,
                192.0,
            ),
        }
    }

    pub fn visible_rows(&self) -> usize {
        ((self.rows.max.y - self.rows.min.y) / ROW_HEIGHT).floor() as usize
    }

    pub fn visible_fields(&self) -> usize {
        ((self.inspector.max.y - self.inspector.min.y) / ROW_HEIGHT).floor() as usize
    }

    pub fn visible_panel_rows(&self) -> usize {
        ((self.panel.max.y - self.panel.min.y - 78.0) / PANEL_ROW_HEIGHT).floor() as usize
    }

    fn panel_row(&self, index: usize) -> Rect {
        rect(
            self.panel.min.x + 12.0,
            self.panel.min.y + 70.0 + PANEL_ROW_HEIGHT * index as f32,
            self.panel.max.x - self.panel.min.x - 24.0,
            PANEL_ROW_HEIGHT - 2.0,
        )
    }
}

struct Item {
    bounds: Rect,
    label: String,
    detail: Option<String>,
    indent: f32,
    color: [f32; 4],
    action: Option<Action>,
}

#[derive(Default)]
pub(crate) struct Actions(Vec<Item>);

impl Actions {
    pub fn new(state: &Hierarchy<'_>, layout: &Layout) -> Self {
        let mut list = Self::default();
        if let Some(dialog) = &state.dialog {
            let start = layout.dialog.min;
            list.buttons(
                start + Vec2::new(16.0, 148.0),
                90.0,
                &[
                    (dialog.confirm_label(), Action::Confirm),
                    ("Cancel", Action::Cancel),
                ],
            );
            return list;
        }
        if let Some(panel) = state.panel {
            let origin = layout.panel.min + Vec2::new(12.0, 34.0);
            let width = ((layout.panel.max.x - origin.x - 12.0) / 3.0).min(130.0);
            match panel {
                Panel::Systems | Panel::Section(_) => {
                    let back = if matches!(panel, Panel::Systems) {
                        Action::Cancel
                    } else {
                        Action::Systems
                    };
                    list.buttons(
                        origin,
                        width,
                        &[(
                            if matches!(panel, Panel::Systems) {
                                "Close"
                            } else {
                                "Back"
                            },
                            back,
                        )],
                    );
                    let rows = Self::panel_rows(state, panel);
                    let visible = layout.visible_panel_rows();
                    let first = state.panel_offset.min(rows.len().saturating_sub(visible));
                    for (i, (label, action)) in
                        rows.into_iter().skip(first).take(visible).enumerate()
                    {
                        list.0.push(Item {
                            bounds: layout.panel_row(i),
                            label,
                            detail: None,
                            indent: 9.0,
                            color: if action.is_some() { BUTTON } else { PANEL },
                            action,
                        });
                    }
                }
                Panel::Console => list.buttons(origin, width, &[("Close", Action::Cancel)]),
                Panel::Assets(target) => {
                    let mut tools = vec![
                        ("Close", Action::Cancel),
                        ("Refresh", Action::RefreshAssets),
                    ];
                    if target.is_some() {
                        tools.push(("Clear mesh", Action::AssignMesh(None)));
                    }
                    list.buttons(origin, width, &tools);
                    let entries = state.document.assets.entries(target.is_some());
                    let visible = layout.visible_panel_rows();
                    let first = state
                        .panel_offset
                        .min(entries.len().saturating_sub(visible));
                    for (index, (guid, asset)) in
                        entries.into_iter().skip(first).take(visible).enumerate()
                    {
                        list.0.push(Item {
                            bounds: layout.panel_row(index),
                            label: asset.path.display().to_string(),
                            detail: Some(
                                if target.is_none()
                                    && asset.path.to_string_lossy().ends_with(".prefab.ron")
                                {
                                    format!("Instantiate prefab · {guid}")
                                } else {
                                    guid.to_string()
                                },
                            ),
                            indent: 9.0,
                            color: BUTTON,
                            action: if target.is_some() {
                                Some(Action::AssignMesh(Some(guid)))
                            } else if asset.path.to_string_lossy().ends_with(".prefab.ron") {
                                Some(Action::Place(guid))
                            } else if asset
                                .path
                                .extension()
                                .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
                            {
                                Some(Action::Audition(guid))
                            } else {
                                None
                            },
                        });
                    }
                }
            }
            return list;
        }
        let toolbar_width = (layout.size.x - 32.0).max(0.0);
        let file_width = (toolbar_width * 0.63).min(496.0);
        list.buttons(
            Vec2::new(16.0, 39.0),
            file_width / 4.0,
            &[
                ("New level", Action::New),
                ("Open", Action::Open),
                ("Save", Action::Save),
                (
                    if state.play.is_some() {
                        "Stop"
                    } else if state.play_after_build {
                        "Building…"
                    } else {
                        "Play"
                    },
                    Action::Play,
                ),
            ],
        );
        list.buttons(
            Vec2::new(16.0 + file_width, 39.0),
            ((toolbar_width - file_width) / 5.0).min(105.0),
            &[
                ("Assets", Action::BrowseAssets),
                ("Systems", Action::Systems),
                ("Console", Action::Console),
                ("Undo", Action::Undo),
                ("Redo", Action::Redo),
            ],
        );
        for item in &mut list.0 {
            let disabled = match item.action {
                Some(Action::Play) => {
                    state.document.project.play.is_none() || state.play_after_build
                }
                Some(Action::Undo) => state.document.truth().journal().is_empty(),
                Some(Action::Redo) => !state.document.truth().can_redo(),
                _ => false,
            };
            if disabled {
                item.action = None;
                item.color = PANEL;
            }
        }
        let selected = state.document.selected;
        let tools = if state.moving.is_some() {
            vec![("Move to root", Action::Root), ("Cancel", Action::Cancel)]
        } else if let Some(id) = selected {
            let mut tools = vec![("Add child", Action::Add)];
            if state.document.can_rename(id) {
                tools.push(("Rename", Action::Rename));
            }
            tools.extend([("Move", Action::Move), ("Delete", Action::Delete)]);
            tools
        } else {
            vec![("Add root", Action::Add)]
        };
        let width = layout.rows.max.x - layout.rows.min.x;
        let button_width = if state.moving.is_some() {
            (width / 2.0).min(124.0)
        } else {
            (width / 4.0).min(124.0)
        };
        list.buttons(Vec2::new(16.0, 104.0), button_width, &tools);
        let rows = state.document.hierarchy();
        let first = state
            .offset
            .min(rows.len().saturating_sub(layout.visible_rows()));
        for (index, row) in rows
            .into_iter()
            .skip(first)
            .take(layout.visible_rows())
            .enumerate()
        {
            list.0.push(Item {
                bounds: rect(
                    layout.rows.min.x,
                    layout.rows.min.y + ROW_HEIGHT * index as f32,
                    layout.rows.max.x - layout.rows.min.x,
                    ROW_HEIGHT - 1.0,
                ),
                label: state.document.name(row.id),
                detail: None,
                indent: (row.depth as f32 * 16.0)
                    .min((layout.rows.max.x - layout.rows.min.x) * 0.7)
                    + 14.0,
                color: if selected == Some(row.id) {
                    ACTIVE
                } else {
                    PANEL
                },
                action: Some(Action::Select(Some(row.id))),
            });
        }
        if let Some(id) = selected {
            list.inspector(state, layout, id);
            if state.moving.is_none() {
                let tools: Vec<_> = [
                    ("Move", Mode::Translate),
                    ("Rotate", Mode::Rotate),
                    ("Scale", Mode::Scale),
                ]
                .into_iter()
                .filter(|(_, mode)| state.document.can_transform(id, *mode))
                .map(|(label, mode)| (label, Action::Gizmo(mode)))
                .collect();
                let start = layout.scene.min + Vec2::new(82.0, -30.0);
                let width = ((layout.scene.max.x - start.x) / 3.0).clamp(0.0, 85.0);
                let first = list.0.len();
                list.buttons(start, width, &tools);
                for item in &mut list.0[first..] {
                    if let Some(Action::Gizmo(mode)) = item.action
                        && state.gizmo.mode == Some(mode)
                    {
                        item.color = ACTIVE;
                    }
                }
            }
        }
        list
    }

    fn inspector(&mut self, state: &Hierarchy<'_>, layout: &Layout, id: engine_scene::ObjectId) {
        let rows = Self::inspector_rows(state, id);
        let visible = layout.visible_fields();
        let first = state
            .inspector_offset
            .min(rows.len().saturating_sub(visible));
        for (index, (label, action)) in rows.into_iter().skip(first).take(visible).enumerate() {
            self.0.push(Item {
                bounds: rect(
                    layout.inspector.min.x,
                    layout.inspector.min.y + ROW_HEIGHT * index as f32,
                    layout.inspector.max.x - layout.inspector.min.x,
                    ROW_HEIGHT - 1.0,
                ),
                label,
                detail: None,
                indent: 9.0,
                color: if action.is_some() { BUTTON } else { PANEL },
                action,
            });
        }
    }

    pub fn inspector_rows(
        state: &Hierarchy<'_>,
        id: engine_scene::ObjectId,
    ) -> Vec<(String, Option<Action>)> {
        let truth = state.document.truth();
        let Some(object) = truth.object(id) else {
            return Vec::new();
        };
        let fields = state.document.fields(id);
        let mut rows = Vec::new();
        if object.property("placement").is_some() {
            let link = truth
                .prefab(id)
                .map(|p| p.asset().to_string())
                .unwrap_or_else(|e| e.to_string());
            return vec![
                (format!("Prefab · {link}"), None),
                (
                    "Override root name".into(),
                    Some(Action::Override(id, "name")),
                ),
                (
                    "Override root position".into(),
                    Some(Action::Override(id, "position")),
                ),
            ];
        }
        for field in fields.iter().filter(|field| {
            field.name != "components" && Section::default_input(field.name).is_none()
        }) {
            let editor = field_editor(truth.registry(), field);
            let value = match (editor, object.property(field.name)) {
                (None, _) => "Read only".to_owned(),
                (Some(_), None) => "Unset".to_owned(),
                (Some(editor), Some(value)) => {
                    (editor.format)(value).unwrap_or_else(|_| "Invalid value".to_owned())
                }
            };
            let action = editor
                .filter(|_| state.moving.is_none())
                .map(|_| Action::EditField(id, field.name));
            rows.push((format!("{}  ·  {value}", label(field)), action));
        }
        rows.extend(Self::component_rows(state, id));
        rows
    }

    fn component_rows(
        state: &Hierarchy<'_>,
        id: engine_scene::ObjectId,
    ) -> Vec<(String, Option<Action>)> {
        let mut rows = Vec::new();
        match state.document.component_values(id) {
            Ok(values) => {
                for (c, (name, schema)) in state.document.project.components.iter().enumerate() {
                    if let Some(fields) = values.get(name) {
                        rows.push((name.clone(), None));
                        for (f, (key, default)) in schema.iter().enumerate() {
                            let value = crate::project::display(fields.get(key).unwrap_or(default));
                            rows.push((
                                format!("{key}  ·  {value}"),
                                Some(Action::Component(id, c, Some(f))),
                            ));
                        }
                    } else {
                        rows.push((format!("+ {name}"), Some(Action::Component(id, c, None))));
                    }
                }
            }
            Err(error) => rows.push((error, None)),
        }
        rows
    }

    pub fn panel_rows(state: &Hierarchy<'_>, panel: Panel) -> Vec<(String, Option<Action>)> {
        let doc = &state.document;
        let Panel::Section(section) = panel else {
            return Section::ALL
                .iter()
                .map(|&(s, name)| (name.into(), Some(Action::Section(s))))
                .collect();
        };
        if section == Section::Primitives {
            use engine_scene::PrimitiveShape::*;
            let setting = if state.preferences.colliders {
                "On"
            } else {
                "Off"
            };
            let mut rows = vec![(
                format!("Add collider to new primitives · {setting}"),
                Some(Action::ToggleColliders),
            )];
            for shape in [Cube, Plane, Cylinder, Sphere] {
                let target = if doc.selected.is_some() {
                    "child"
                } else {
                    "root"
                };
                rows.push((
                    format!("Add {shape:?} as {target}"),
                    Some(Action::CreatePrimitive(shape)),
                ));
            }
            return rows;
        }
        if matches!(section, Section::Project | Section::Tools)
            && doc.project.root.as_os_str().is_empty()
        {
            return vec![(
                "Open a project to configure its launch and tools".into(),
                None,
            )];
        }
        if section == Section::Project {
            return Setting::ALL
                .iter()
                .map(|&(s, name)| {
                    (
                        format!("{name} · {}", doc.project.setting(s)),
                        Some(Action::Setting(s)),
                    )
                })
                .collect();
        }
        if section == Section::Tools {
            return [
                ("Cook mesh assets", "cook"),
                ("Hot reload game UI", "reload"),
                ("Profile game", "profile"),
                ("Build game", "build"),
                ("Package game", "package"),
            ]
            .iter()
            .filter(|&&(_, key)| key != "package" || doc.project.tools.contains_key(key))
            .map(|&(name, key)| (name.into(), Some(Action::Tool(key))))
            .collect();
        }
        let Some(id) = doc
            .selected
            .filter(|&id| doc.fields(id).iter().any(|f| f.name == "components"))
        else {
            return vec![("Select a level node in the hierarchy".into(), None)];
        };
        if section == Section::Logic {
            let mut rows = Self::component_rows(state, id);
            if rows.is_empty() {
                rows.push(("No game components registered in this project".into(), None));
            }
            return rows;
        }
        let node = doc.truth().object(id).unwrap();
        if section == Section::Audio {
            let mut rows = Vec::new();
            if let Ok(Some(clip)) = crate::project::read::<AudioClip>(node, "audio") {
                let name = doc
                    .assets
                    .source(clip.0)
                    .map(|a| a.path.display().to_string())
                    .unwrap_or_else(|| clip.0.to_string());
                rows.push((format!("Audition · {name}"), Some(Action::Audition(clip.0))));
                rows.push(("Clear clip".into(), Some(Action::SetAudio(id, None))));
            }
            rows.extend(
                doc.assets
                    .entries(false)
                    .into_iter()
                    .filter(|(_, a)| {
                        a.path
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
                    })
                    .map(|(guid, a)| {
                        (
                            format!("Assign · {}", a.path.display()),
                            Some(Action::SetAudio(id, Some(guid))),
                        )
                    }),
            );
            if rows.is_empty() {
                rows.push((
                    doc.assets
                        .error
                        .clone()
                        .unwrap_or_else(|| "Place a WAV file in assets/ and refresh Assets".into()),
                    None,
                ));
            }
            return rows;
        }
        section
            .fields()
            .iter()
            .filter_map(|&(key, _)| {
                let field = doc.fields(id).iter().find(|f| f.name == key)?;
                let value = field_editor(doc.truth().registry(), field)
                    .zip(node.property(key))
                    .map(|(editor, p)| (editor.format)(p).unwrap_or_else(|e| e))
                    .unwrap_or_else(|| "Unset".into());
                Some((
                    format!("{} · {value}", label(field)),
                    Some(Action::EditField(id, key)),
                ))
            })
            .collect()
    }

    fn buttons(&mut self, start: Vec2, width: f32, items: &[(&str, Action)]) {
        for (index, &(label, action)) in items.iter().enumerate() {
            self.0.push(Item {
                bounds: rect(
                    start.x + index as f32 * width,
                    start.y,
                    (width - 6.0).max(0.0),
                    28.0,
                ),
                label: label.into(),
                detail: None,
                indent: 9.0,
                color: BUTTON,
                action: Some(action),
            });
        }
    }

    pub fn hit(&self, point: Vec2) -> Option<Action> {
        self.0
            .iter()
            .find(|item| contains(item.bounds, point))
            .and_then(|item| item.action)
    }
}

pub(crate) struct View {
    fonts: FontBook,
    atlas: GlyphAtlas,
}

impl View {
    pub fn new() -> Result<Self, Box<dyn Error>> {
        let families = [
            (
                "Interface",
                include_bytes!("../../../crates/ui/tests/fixtures/fonts/ABeeZee-Regular.ttf")
                    .as_slice(),
            ),
            (
                "Fallback",
                include_bytes!("../../../crates/ui/tests/fixtures/fonts/PT_Serif-Web-Regular.ttf")
                    .as_slice(),
            ),
        ];
        let mut fonts = FontBook::default();
        for (family, bytes) in families {
            fonts.add_face(family, bytes.to_vec(), 0, family, 400)?;
        }
        fonts.set_default_families(families.map(|(family, _)| family));
        Ok(Self {
            fonts,
            atlas: GlyphAtlas::default(),
        })
    }

    pub fn draw(
        &mut self,
        state: &Hierarchy<'_>,
        layout: &Layout,
        viewport: Viewport,
        resources: &mut ResourceTable,
        canvas: &mut Canvas,
        preview: &Preview,
    ) -> Result<(), Box<dyn Error>> {
        let preview_error = preview.error();
        let mut text = Labels {
            fonts: &self.fonts,
            glyphs: self.atlas.begin_frame(resources)?,
            viewport,
            canvas,
        };
        let path = state
            .document
            .path()
            .map_or_else(|| "Untitled level".into(), |path| path.to_string_lossy());
        let unsaved = if state.document.is_dirty() {
            "  •  Unsaved"
        } else {
            ""
        };
        text.line(
            &format!("{path}{unsaved}"),
            rect(16.0, 12.0, layout.size.x - 32.0, 23.0),
            TEXT,
        )?;
        text.line("Hierarchy", rect(16.0, 80.0, 150.0, 22.0), TEXT)?;
        if state.moving.is_some() {
            text.line(
                "Choose a new parent",
                rect(102.0, 80.0, layout.rows.max.x - 102.0, 22.0),
                MUTED,
            )?;
        }
        let scene_width = layout.scene.max.x - layout.scene.min.x;
        if layout.scene.min.cmplt(layout.scene.max).all() {
            text.line(
                "Viewport",
                rect(
                    layout.scene.min.x,
                    layout.scene.min.y - 25.0,
                    scene_width,
                    22.0,
                ),
                TEXT,
            )?;
            if let Some((message, color)) = preview_error
                .map(|error| (error, ERROR))
                .or_else(|| (state.document.len() == 0).then_some(("No scene objects", MUTED)))
            {
                text.fill(layout.scene, PANEL);
                text.line(
                    message,
                    Rect {
                        min: layout.scene.min + Vec2::splat(12.0),
                        ..layout.scene
                    },
                    color,
                )?;
            }
            if state.moving.is_none()
                && let Some(mode) = state.gizmo.mode
                && let Some(id) = state.document.selected
                && state.document.can_transform(id, mode)
                && let Some(pose) = state
                    .gizmo
                    .preview()
                    .map(|(_, pose)| pose)
                    .or_else(|| preview.pose(id))
                && let Some(camera) = preview.scene.camera
                && let Some(region) = viewport.pixel_rect(layout.scene)
                && let Some(handles) =
                    Handles::project(camera, region, viewport.display_scale(), pose, mode)
            {
                handles.draw(text.canvas, layout.scene);
            }
        }
        text.fill(layout.rows, PANEL);
        if layout.inspector.min.cmplt(layout.inspector.max).all() {
            let width = layout.inspector.max.x - layout.inspector.min.x;
            let selected = state.document.selected;
            let schema = selected
                .and_then(|id| state.document.registration(id))
                .and_then(|registration| registration.schema());
            let heading = schema
                .and_then(|schema| schema.editor.display_name)
                .map_or_else(
                    || "Inspector".to_owned(),
                    |name| format!("Inspector  ·  {name}"),
                );
            text.line(
                &heading,
                rect(
                    layout.inspector.min.x,
                    layout.inspector.min.y - 25.0,
                    width,
                    22.0,
                ),
                TEXT,
            )?;
            text.fill(layout.inspector, PANEL);
            if selected.is_none() || selected.is_some_and(|id| state.document.fields(id).is_empty())
            {
                text.line(
                    if selected.is_none() {
                        "Select an object"
                    } else {
                        "No properties"
                    },
                    rect(
                        layout.inspector.min.x + 9.0,
                        layout.inspector.min.y + 4.0,
                        width - 18.0,
                        22.0,
                    ),
                    MUTED,
                )?;
            }
        }
        if layout.visible_rows() != 0 && state.document.len() == 0 {
            text.line(
                "Add a root node to start the level",
                rect(29.0, 157.0, layout.rows.max.x - 42.0, 23.0),
                MUTED,
            )?;
        }
        if let Some(id) = state.document.selected {
            text.line(
                &id.to_string(),
                rect(16.0, layout.size.y - 54.0, layout.size.x - 32.0, 22.0),
                MUTED,
            )?;
        }
        if let Some(dialog) = &state.dialog {
            text.fill(
                Rect::from_min_size(Vec2::ZERO, layout.size),
                [0.01, 0.015, 0.025, 0.82],
            );
            text.fill(layout.dialog, PANEL);
            let origin = layout.dialog.min + Vec2::new(16.0, 16.0);
            let width = (layout.dialog.max.x - origin.x - 16.0).max(0.0);
            text.line(
                dialog.heading(state.document.is_dirty()),
                Rect::from_min_size(origin, Vec2::new(width, 22.0)),
                TEXT,
            )?;
            if let Some(entry) = &dialog.entry {
                let entry_box = rect(origin.x, origin.y + 38.0, width, 30.0);
                text.fill(
                    entry_box,
                    if dialog.replace_on_input {
                        ACTIVE
                    } else {
                        BUTTON
                    },
                );
                let label = if entry.is_empty() {
                    "Enter a value"
                } else {
                    entry
                };
                text.line(
                    label,
                    rect(origin.x + 8.0, origin.y + 44.0, width - 16.0, 20.0),
                    TEXT,
                )?;
            }
            if let Some(help) = dialog.help() {
                text.line(help, rect(origin.x, origin.y + 74.0, width, 20.0), MUTED)?;
            }
            text.line(
                &state.notice,
                rect(origin.x, origin.y + 98.0, width, 30.0),
                ERROR,
            )?;
        } else if let Some(panel) = state.panel {
            text.fill(
                Rect::from_min_size(Vec2::ZERO, layout.size),
                [0.01, 0.015, 0.025, 0.82],
            );
            text.fill(layout.panel, PANEL);
            let origin = layout.panel.min + Vec2::new(12.0, 8.0);
            let width = layout.panel.max.x - origin.x - 12.0;
            let heading = match panel {
                Panel::Systems => "Systems",
                Panel::Section(s) => {
                    Section::ALL
                        .iter()
                        .find(|(section, _)| *section == s)
                        .unwrap()
                        .1
                }
                Panel::Assets(Some(_)) => "Asset Browser  ·  Choose a mesh",
                Panel::Assets(None) => "Asset Browser",
                Panel::Console => "Console",
            };
            text.line(heading, rect(origin.x, origin.y, width, 22.0), TEXT)?;
            match panel {
                Panel::Systems | Panel::Section(_) => {}
                Panel::Assets(target) => {
                    if let Some(error) = &state.document.assets.error {
                        text.line(error, layout.panel_row(0), ERROR)?;
                    } else if state.document.assets.entries(target.is_some()).is_empty() {
                        text.line(
                            "No matching files in the project assets directory.",
                            layout.panel_row(0),
                            MUTED,
                        )?;
                    }
                }
                Panel::Console => {
                    let visible = layout.visible_panel_rows();
                    let first = state
                        .panel_offset
                        .min((preview.diagnostics.len() + state.log.len()).saturating_sub(visible));
                    let runtime = state
                        .log
                        .iter()
                        .rev()
                        .map(|line| ("Runtime / tools".to_owned(), line.as_str(), TEXT));
                    let diagnostics = preview.diagnostics.iter().map(|(id, error)| {
                        (
                            format!("{} · {id}", state.document.name(*id)),
                            error.as_str(),
                            ERROR,
                        )
                    });
                    for (index, (heading, message, color)) in runtime
                        .chain(diagnostics)
                        .skip(first)
                        .take(visible)
                        .enumerate()
                    {
                        let bounds = layout.panel_row(index);
                        text.line(&heading, bounds, TEXT)?;
                        text.line(
                            message,
                            Rect {
                                min: bounds.min + Vec2::new(0.0, 20.0),
                                ..bounds
                            },
                            color,
                        )?;
                    }
                    if preview.diagnostics.is_empty() && state.log.is_empty() {
                        text.line(
                            preview_error.unwrap_or("No scene diagnostics."),
                            layout.panel_row(0),
                            if preview_error.is_some() {
                                ERROR
                            } else {
                                MUTED
                            },
                        )?;
                    }
                }
            }
            text.line(
                &state.notice,
                rect(16.0, layout.size.y - 30.0, layout.size.x - 32.0, 24.0),
                ERROR,
            )?;
        } else {
            text.line(
                &state.notice,
                rect(16.0, layout.size.y - 30.0, layout.size.x - 32.0, 24.0),
                ERROR,
            )?;
        }
        for item in Actions::new(state, layout).0 {
            text.fill(item.bounds, item.color);
            text.line(
                &item.label,
                Rect {
                    min: item.bounds.min + Vec2::new(item.indent, 4.0),
                    max: item.bounds.max - Vec2::new(5.0, 0.0),
                },
                TEXT,
            )?;
            if let Some(detail) = item.detail {
                text.line(
                    &detail,
                    Rect {
                        min: item.bounds.min + Vec2::new(item.indent, 23.0),
                        max: item.bounds.max - Vec2::new(5.0, 0.0),
                    },
                    MUTED,
                )?;
            }
        }
        Ok(())
    }
}

struct Labels<'a, 'gpu> {
    fonts: &'a FontBook,
    glyphs: GlyphFrame<'gpu>,
    viewport: Viewport,
    canvas: &'a mut Canvas,
}

impl Labels<'_, '_> {
    fn line(&mut self, value: &str, bounds: Rect, color: [f32; 4]) -> Result<(), Box<dyn Error>> {
        if value.is_empty() || !bounds.min.cmplt(bounds.max).all() {
            return Ok(());
        }
        let style = Typography {
            font_size: 14.0,
            ..Default::default()
        };
        let layout = self.fonts.prepare(value, &style, None)?;
        self.canvas.push_clip(bounds);
        self.glyphs
            .draw_text(self.canvas, self.viewport, &layout, bounds.min, color)?;
        self.canvas.pop_clip();
        Ok(())
    }

    fn fill(&mut self, bounds: Rect, color: [f32; 4]) {
        self.canvas.solid_quad(bounds, Affine2::IDENTITY, color);
    }
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_min_size(Vec2::new(x, y), Vec2::new(width, height))
}
