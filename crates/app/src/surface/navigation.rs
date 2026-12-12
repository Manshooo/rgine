use super::{CellId, Surface};
use crate::runtime::RuntimeId;
use engine_core::glam::DVec3;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};

/// Terminal notification for one order, delivered once to its scheduler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteResult {
    /// Arrived at the requested point.
    Reached,
    /// Superseded or explicitly stopped.
    Cancelled,
    /// The current position or destination is blocked, or no free path exists.
    Unreachable,
}

impl Surface {
    /// A* through unreserved cells. Includes both endpoints, even for a
    /// same-cell query. Edge weights and heuristic use great-circle distance.
    pub fn path(&self, start: CellId, goal: CellId) -> Option<Vec<CellId>> {
        let target = self.site(goal)?.direction;
        self.site(start)?;
        if self.occupant(start).is_some() || self.occupant(goal).is_some() {
            return None;
        }
        let mut costs = HashMap::from([(start.index, (0., start.index))]);
        let mut open = BinaryHeap::from([Reverse((0u64, start.index, 0u64))]);
        while let Some(Reverse((_, i, bits))) = open.pop() {
            let distance = f64::from_bits(bits);
            if distance > costs[&i].0 {
                continue;
            }
            if i == goal.index {
                let mut path = vec![goal];
                let mut cursor = i;
                while cursor != start.index {
                    cursor = costs[&cursor].1;
                    path.push(self.id(cursor));
                }
                path.reverse();
                return Some(path);
            }
            let site = &self.sites[i as usize];
            for &next in site.neighbors() {
                if self.owners.contains_key(&next) {
                    continue;
                }
                let direction = self.sites[next as usize].direction;
                let cost = distance + site.direction.angle_between(direction);
                if costs.get(&next).is_some_and(|&(known, _)| known <= cost) {
                    continue;
                }
                costs.insert(next, (cost, i));
                let estimate = cost + direction.angle_between(target);
                // IEEE-754 bit order is numeric for finite non-negative costs.
                open.push(Reverse((estimate.to_bits(), next, cost.to_bits())));
            }
        }
        None
    }
}

/// Continuous body-local motion. A route belongs to one agent on one body.
/// The caller decides when to issue orders and how far to move per step.
pub struct Route {
    body: RuntimeId,
    position: DVec3,
    goal: Option<DVec3>,
    waypoints: VecDeque<(CellId, DVec3)>,
    planned: Option<u64>,
}

impl Route {
    /// Project a nonzero local position onto the sphere.
    pub fn new(surface: &Surface, position: DVec3) -> Option<Self> {
        Some(Self {
            body: surface.body,
            position: position.try_normalize()? * surface.radius,
            goal: None,
            waypoints: VecDeque::new(),
            planned: None,
        })
    }

    /// Current local position in metres, including partial segments.
    pub fn position(&self) -> DVec3 {
        self.position
    }

    /// Queue a point on this body. Returns the old order's cancellation,
    /// if any. The next advance reports invalid or unreachable targets.
    pub fn order(&mut self, point: DVec3) -> Option<RouteResult> {
        let previous = self.cancel();
        self.goal = Some(point);
        previous
    }

    /// Stop without changing the current position.
    pub fn cancel(&mut self) -> Option<RouteResult> {
        self.planned = None;
        self.waypoints.clear();
        self.goal.take().map(|_| RouteResult::Cancelled)
    }

    fn plan(&mut self, surface: &Surface, goal: DVec3) -> Option<()> {
        let start = surface.locate(self.position)?;
        // An unrelated reservation must not turn a moving agent back
        // towards its previous cell center.
        if self.planned.is_some()
            && surface.occupant(start).is_none()
            && self
                .waypoints
                .iter()
                .all(|&(id, _)| surface.occupant(id).is_none())
        {
            self.planned = Some(surface.revision);
            return Some(());
        }
        let end = surface.locate(goal)?;
        let path = surface.path(start, end)?;
        self.waypoints.clear();
        // Travel inside the current convex cell before crossing any edge.
        if path.len() > 1 {
            self.waypoints
                .extend(path.into_iter().map(|id| (id, surface.center(id).unwrap())));
        }
        self.waypoints
            .push_back((end, goal.normalize() * surface.radius));
        self.planned = Some(surface.revision);
        Some(())
    }

    /// Spend at most `metres` along spherical arcs. Replan on obstruction
    /// before moving. An invalid budget leaves the route pending.
    pub fn advance(&mut self, surface: &Surface, mut metres: f64) -> Option<RouteResult> {
        let goal = self.goal?;
        if !metres.is_finite() || metres < 0. {
            return None;
        }
        if surface.body != self.body
            || (self.planned != Some(surface.revision) && self.plan(surface, goal).is_none())
        {
            self.cancel();
            return Some(RouteResult::Unreachable);
        }
        while let Some(&(_, next)) = self.waypoints.front() {
            let a = self.position.normalize();
            let b = next.normalize();
            let angle = a.cross(b).length().atan2(a.dot(b));
            let distance = angle * surface.radius;
            if distance > metres {
                if metres > 0. {
                    let tangent = a.cross(b).cross(a).normalize();
                    let (sin, cos) = (metres / surface.radius).sin_cos();
                    self.position = (a * cos + tangent * sin) * surface.radius;
                }
                return None;
            }
            metres -= distance;
            self.position = next;
            self.waypoints.pop_front();
        }
        self.cancel();
        Some(RouteResult::Reached)
    }
}
