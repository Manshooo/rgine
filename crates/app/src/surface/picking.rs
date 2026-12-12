use super::{CellId, Surface};
use crate::reference::{FrameSnapshot, Pose};
use engine_core::glam::DVec3;

impl Surface {
    /// Intersect a view-space ray with this body's near hemisphere. The
    /// camera and body origins must be evaluated at the snapshot's instant.
    pub fn pick(&self, snapshot: &FrameSnapshot, eye: Pose, ray: DVec3) -> Option<CellId> {
        let eye = snapshot.convert(eye, self.body.frame()).ok()?;
        let direction = eye.orientation * ray.try_normalize()?;
        let along = -eye.position.dot(direction);
        if along <= 0. {
            return None;
        }
        let closest = eye.position + direction * along;
        let offset_sq = self.radius * self.radius - closest.length_squared();
        if offset_sq < 0. || along < offset_sq.sqrt() {
            return None;
        }
        self.locate(closest - direction * offset_sq.sqrt())
    }
}

/// Input for [Landing::update]. Route HUD events before world actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandingAction {
    /// Leave selection completely unchanged.
    Consumed,
    /// Choose the orbital focus for the camera approach.
    Focus,
    /// Preview a free site after the camera has arrived.
    Hover,
    /// Request landing on the previously highlighted site.
    Confirm,
}

/// Selection state for a camera. Reset on leaving the surface view.
/// The caller drives zoom and supplies the game's candidate filter.
#[derive(Debug, Default)]
pub struct Landing {
    region: Option<CellId>,
    highlight: Option<CellId>,
}

impl Landing {
    /// Stable camera target, attached to the selected body.
    pub fn region(&self) -> Option<CellId> {
        self.region
    }

    /// The last valid close-up preview.
    pub fn highlight(&self) -> Option<CellId> {
        self.highlight
    }

    /// Supply the latest [Surface::pick] result (including misses). Only a
    /// confirmation matching the last preview returns a placement address.
    /// The caller can then atomically reserve its game-defined footprint.
    pub fn update(
        &mut self,
        surface: &Surface,
        action: LandingAction,
        hit: Option<CellId>,
        valid: impl FnOnce(CellId) -> bool,
    ) -> Option<CellId> {
        if action == LandingAction::Consumed {
            return None;
        }
        if self.region.is_some_and(|id| id.body != surface.body) {
            *self = Self::default();
        }
        let hit = hit.filter(|&id| surface.site(id).is_some());
        if action == LandingAction::Focus {
            self.region = hit;
            self.highlight = None;
            return None;
        }
        self.region?;
        let previous = self.highlight;
        self.highlight = hit.filter(|&id| surface.occupant(id).is_none() && valid(id));
        if action == LandingAction::Confirm && self.highlight == previous {
            return self.highlight.take();
        }
        None
    }
}
