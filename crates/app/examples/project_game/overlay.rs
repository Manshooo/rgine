use engine_app::{App, canvas::Viewport, render_resources::ResourceError};
use engine_asset::SourceFiles;
use engine_scene::{CompiledScene, project::ProjectNode};
use engine_ui::{
    StyleSheet, WidgetTree,
    canvas::UiDrawList,
    geometry,
    text::{FontBook, canvas::GlyphAtlas},
};
use std::{
    error::Error,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub struct Panel {
    tree: WidgetTree,
    style: StyleSheet,
}

impl Panel {
    pub fn from_node(node: &ProjectNode) -> Result<Option<Self>, Box<dyn Error>> {
        let Some(xml) = &node.systems.layout else {
            return Ok(None);
        };
        Ok(Some(Self {
            tree: WidgetTree::parse(&node.id, xml)?,
            style: StyleSheet::parse(&node.id, node.systems.style.as_deref().unwrap_or(""))?,
        }))
    }
}

fn read_panels(sources: &mut SourceFiles, path: &Path) -> Result<Vec<Panel>, Box<dyn Error>> {
    let scene: CompiledScene<ProjectNode> = ron::de::from_bytes(&sources.read(path)?)?;
    let mut panels = Vec::new();
    scene
        .instantiate(|_, _, node, _| {
            panels.extend(Panel::from_node(node).map_err(|e| e.to_string())?);
            Ok::<_, String>(())
        })
        .map_err(|e| e.to_string())?;
    Ok(panels)
}

pub fn install(app: App, mut panels: Vec<Panel>, path: PathBuf) -> Result<App, Box<dyn Error>> {
    let mut sources = SourceFiles::default();
    // The editor can publish its first change while the game is still starting.
    if path.exists() {
        panels = read_panels(&mut sources, &path)?;
    } else {
        let _ = sources.read(&path);
    }
    let mut last_poll = Instant::now();
    let mut fonts = FontBook::default();
    fonts.add_face(
        "PT Serif",
        include_bytes!("../../../ui/tests/fixtures/fonts/PT_Serif-Web-Regular.ttf").to_vec(),
        0,
        "HUD",
        400,
    )?;
    fonts.set_default_families(["HUD"]);
    let mut atlas = GlyphAtlas::default();
    let mut cached: Option<(Viewport, Vec<UiDrawList>)> = None;
    Ok(app.with_canvas(move |_, viewport, resources, canvas| {
        if last_poll.elapsed() >= Duration::from_millis(200) {
            last_poll = Instant::now();
            if sources.changed() {
                match read_panels(&mut sources, &path) {
                    Ok(next) => {
                        panels = next;
                        cached = None;
                        println!("Reloaded game UI");
                    }
                    Err(e) => eprintln!("Game UI reload failed: {e}"),
                }
            }
        }
        if panels.is_empty() {
            return Ok(());
        }
        if cached.as_ref().is_none_or(|(old, _)| *old != viewport) {
            let mut lists = Vec::new();
            for panel in &panels {
                let styled = panel.style.resolve(&panel.tree, |_, _| Default::default());
                let layout =
                    geometry::layout(&styled, viewport.logical_size().to_array(), &fonts, |_| {
                        None
                    })
                    .map_err(draw_error)?;
                lists.push(UiDrawList::prepare(layout));
            }
            cached = Some((viewport, lists));
        }
        let mut glyphs = atlas.begin_frame(resources).map_err(draw_error)?;
        for list in &cached.as_ref().unwrap().1 {
            list.draw(canvas, viewport, &mut glyphs, |_| None)
                .map_err(draw_error)?;
        }
        Ok(())
    }))
}

fn draw_error(e: impl std::fmt::Display) -> ResourceError {
    ResourceError::InvalidDescriptor(e.to_string())
}
