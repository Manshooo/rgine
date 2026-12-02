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
    hierarchy::{Action, Hierarchy, contains},
    inspector::{field_editor, label},
};

const TEXT: [f32; 4] = [0.82, 0.88, 0.94, 1.0];
const MUTED: [f32; 4] = [0.45, 0.54, 0.66, 1.0];
const PANEL: [f32; 4] = [0.034, 0.046, 0.066, 1.0];
const BUTTON: [f32; 4] = [0.067, 0.093, 0.13, 1.0];
const ACTIVE: [f32; 4] = [0.031, 0.20, 0.27, 1.0];
const ERROR: [f32; 4] = [1.0, 0.46, 0.22, 1.0];
const ROW_HEIGHT: f32 = 26.0;

pub(crate) struct Layout {
    size: Vec2,
    pub rows: Rect,
    pub scene: Rect,
    pub inspector: Rect,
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
}

struct Item {
    bounds: Rect,
    label: String,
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
        list.buttons(
            Vec2::new(16.0, 39.0),
            (layout.size.x - 32.0).clamp(0.0, 496.0) / 3.0,
            &[
                ("New level", Action::New),
                ("Open", Action::Open),
                ("Save", Action::Save),
            ],
        );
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
        }
        list
    }

    fn inspector(&mut self, state: &Hierarchy<'_>, layout: &Layout, id: engine_scene::ObjectId) {
        let truth = state.document.truth();
        let Some(object) = truth.object(id) else {
            return;
        };
        let fields = state.document.fields(id);
        let visible = layout.visible_fields();
        let first = state
            .inspector_offset
            .min(fields.len().saturating_sub(visible));
        for (index, field) in fields.iter().skip(first).take(visible).enumerate() {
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
            self.0.push(Item {
                bounds: rect(
                    layout.inspector.min.x,
                    layout.inspector.min.y + ROW_HEIGHT * index as f32,
                    layout.inspector.max.x - layout.inspector.min.x,
                    ROW_HEIGHT - 1.0,
                ),
                label: format!("{}  ·  {value}", label(field)),
                indent: 9.0,
                color: if action.is_some() { BUTTON } else { PANEL },
                action,
            });
        }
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
        preview_error: Option<&str>,
    ) -> Result<(), Box<dyn Error>> {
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
