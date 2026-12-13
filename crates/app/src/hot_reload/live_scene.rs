use std::{fmt, io, path::PathBuf, time::Instant};

use engine_asset::{AssetGuid, SourceFiles};
use engine_core::TypeRegistry;
use engine_ecs::{Entity, World};
use engine_scene::{
    CompileError, ObjectId, PrimitiveError, SceneCompiler, SceneEntities, SceneEntityCommands,
    SceneReferences, SceneUpdateError, TruthObject, load_scene,
};

use super::{POLL_INTERVAL, source_error};

/// A game rejection, optionally identifying the property to trace through overrides.
#[derive(Debug)]
pub struct SceneIssue {
    field: Option<String>,
    reason: String,
}

impl SceneIssue {
    pub fn node(reason: impl fmt::Display) -> Self {
        Self {
            field: None,
            reason: reason.to_string(),
        }
    }

    pub fn field(field: impl Into<String>, reason: impl fmt::Display) -> Self {
        Self {
            field: Some(field.into()),
            reason: reason.to_string(),
        }
    }
}

impl From<PrimitiveError> for SceneIssue {
    fn from(error: PrimitiveError) -> Self {
        Self::field(error.field, error.reason)
    }
}

impl fmt::Display for SceneIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(field) = &self.field {
            write!(f, "property {field}: ")?;
        }
        f.write_str(&self.reason)
    }
}

type Lookup<'a> = dyn FnMut(AssetGuid, &mut SourceFiles) -> io::Result<Option<PathBuf>> + 'a;
type Lower<'a, T> =
    dyn FnMut(ObjectId, &TruthObject, &SceneReferences<'_>) -> Result<T, SceneIssue> + 'a;
type Prepare<'a, T> =
    dyn FnMut(&mut SceneEntityCommands<'_>, &T, &SceneEntities<'_>) -> Result<(), SceneIssue> + 'a;

/// One linked game scene paired with one world, using a persistent compiler.
pub struct LiveScene<'a, T> {
    registry: &'a TypeRegistry,
    root: PathBuf,
    lookup: Box<Lookup<'a>>,
    lower: Box<Lower<'a, T>>,
    prepare: Box<Prepare<'a, T>>,
    compiler: SceneCompiler<'a>,
    active: Vec<PathBuf>,
    watched: SourceFiles,
    last_poll: Instant,
}

impl<'a, T> LiveScene<'a, T> {
    /// Resolve and apply the first snapshot before simulation. Use deterministic
    /// lowering and queue the complete authored component update (including
    /// removals) via commands. Keep validation free of external side effects.
    pub fn load(
        world: &mut World,
        registry: &'a TypeRegistry,
        root: impl Into<PathBuf>,
        lookup: impl FnMut(AssetGuid, &mut SourceFiles) -> io::Result<Option<PathBuf>> + 'a,
        lower: impl FnMut(ObjectId, &TruthObject, &SceneReferences<'_>) -> Result<T, SceneIssue> + 'a,
        prepare: impl FnMut(
            &mut SceneEntityCommands<'_>,
            &T,
            &SceneEntities<'_>,
        ) -> Result<(), SceneIssue>
        + 'a,
    ) -> io::Result<Self> {
        let mut live = Self {
            registry,
            root: root.into(),
            lookup: Box::new(lookup),
            lower: Box::new(lower),
            prepare: Box::new(prepare),
            compiler: SceneCompiler::new(registry),
            active: Vec::new(),
            watched: SourceFiles::default(),
            last_poll: Instant::now(),
        };
        live.reload(world)?;
        Ok(live)
    }

    pub fn entity(&self, world: &World, object: ObjectId) -> Option<Entity> {
        self.compiler.entity(world, object)
    }

    pub fn object(&self, world: &World, entity: Entity) -> Option<ObjectId> {
        self.compiler.object(world, entity)
    }

    /// Throttled refresh for [`crate::App::run_scene_with_refresh`].
    pub fn poll(&mut self, world: &mut World) -> io::Result<bool> {
        if self.last_poll.elapsed() < POLL_INTERVAL {
            return Ok(false);
        }
        self.last_poll = Instant::now();
        self.refresh_if_changed(world)
    }

    /// Check immediately, e.g. in a headless game loop. A rejected candidate
    /// leaves the live scene intact and reports the error once per change.
    pub fn refresh_if_changed(&mut self, world: &mut World) -> io::Result<bool> {
        if !self.watched.changed() {
            return Ok(false);
        }
        self.reload(world)?;
        Ok(true)
    }

    fn reload(&mut self, world: &mut World) -> io::Result<()> {
        let mut attempt = SourceFiles::default();
        let result = self.apply(world, &mut attempt);
        if result.is_ok() {
            self.active = attempt.paths().map(ToOwned::to_owned).collect();
        } else {
            attempt.watch_missing(&self.active);
        }
        self.watched = attempt;
        result
    }

    fn apply(&mut self, world: &mut World, inputs: &mut SourceFiles) -> io::Result<()> {
        let scene = load_scene(self.registry, &self.root, inputs, &mut self.lookup)?;
        self.compiler
            .update(world, scene.truth(), &mut self.lower, &mut self.prepare)
            .map_err(|error| {
                let (object, issue) = match &error {
                    SceneUpdateError::Compile(CompileError::Object { object, source })
                    | SceneUpdateError::Prepare { object, source } => (*object, source),
                    _ => return source_error(&self.root, error),
                };
                // Always use the attempted snapshot, even for newly inserted or
                // newly overridden fields that have never been live.
                match scene.origin(object, issue.field.as_deref()) {
                    Some(origin) => io::Error::other(format!("{origin}: {error}")),
                    None => source_error(&self.root, error),
                }
            })
    }
}
