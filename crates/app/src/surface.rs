//! Closed, body-local Voronoi cells, picking, reservations and routes (ADR 0052).
//! Keep one authoritative surface per body, independently of its render views.

mod grid;
mod navigation;
mod picking;

use crate::runtime::RuntimeId;
use engine_core::glam::DVec3;
use std::collections::{HashMap, HashSet};

pub use navigation::{Route, RouteResult};
pub use picking::{Landing, LandingAction};

/// A stable address within a body's generation. Use a new body ID when
/// replacing the grid with a different generation or resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CellId {
    /// Runtime identity of the planet.
    pub body: RuntimeId,
    /// Zero-based site in generator traversal order.
    pub index: u32,
}

/// Why a game-supplied list of cells could not be acquired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlacementError {
    /// No cells were supplied.
    Empty,
    /// Wrong body or out of bounds.
    Invalid(CellId),
    /// A cell occurs more than once.
    Duplicate(CellId),
    /// Conflicting cell and its current holder.
    Occupied(CellId, RuntimeId),
    /// The requesting object already holds a footprint.
    AlreadyPlaced(RuntimeId),
}

/// An icosahedral grid and its exclusive reservations.
pub struct Surface {
    body: RuntimeId,
    radius: f64,
    sites: Vec<grid::Site>,
    owners: HashMap<u32, RuntimeId>,
    footprints: HashMap<RuntimeId, Vec<CellId>>,
    revision: u64,
}

impl Surface {
    /// Version of the numbering and placement of sites used by [Self::generate].
    pub const VERSION: u32 = 1;

    /// Subdivide each of 20 faces into `frequency²` triangles. Frequencies
    /// 1..=512 yield `10 * frequency² + 2` sites. Radius is in metres.
    pub fn generate(body: RuntimeId, seed: u64, frequency: u16, radius: f64) -> Option<Self> {
        if !(1..=512).contains(&frequency) || !radius.is_finite() || radius <= 0. {
            return None;
        }
        Some(Self {
            body,
            radius,
            sites: grid::generate(seed, frequency as usize),
            owners: HashMap::new(),
            footprints: HashMap::new(),
            revision: 0,
        })
    }

    fn id(&self, index: u32) -> CellId {
        CellId {
            body: self.body,
            index,
        }
    }

    fn site(&self, id: CellId) -> Option<&grid::Site> {
        if id.body != self.body {
            return None;
        }
        self.sites.get(id.index as usize)
    }

    /// All addresses in local ID order.
    pub fn cells(&self) -> impl ExactSizeIterator<Item = CellId> + '_ {
        (0..self.sites.len() as u32).map(|i| self.id(i))
    }

    /// First generator face containing this site, including shared edges.
    pub fn patch(&self, id: CellId) -> Option<u8> {
        Some(self.site(id)?.patch)
    }

    /// Body-local surface position in metres.
    pub fn center(&self, id: CellId) -> Option<DVec3> {
        Some(self.site(id)?.direction * self.radius)
    }

    /// Counterclockwise as viewed from outside. Invalid addresses have no neighbors.
    pub fn neighbors(&self, id: CellId) -> impl Iterator<Item = CellId> + '_ {
        self.site(id)
            .into_iter()
            .flat_map(|s| s.neighbors())
            .map(|&i| self.id(i))
    }

    /// Spherical Voronoi corners, counterclockwise from the edge between
    /// neighbors zero and one. Adjacent cells share the same bisectors.
    pub fn corners(&self, id: CellId) -> Option<Vec<DVec3>> {
        let site = self.site(id)?;
        let ring = site.neighbors();
        let edge = |i: usize| self.sites[ring[i] as usize].direction - site.direction;
        Some(
            (0..ring.len())
                .map(|i| edge(i).cross(edge((i + 1) % ring.len())).normalize() * self.radius)
                .collect(),
        )
    }

    /// Closest site to a body-local direction. Resolve shared boundaries
    /// deterministically from a fixed starting site.
    pub fn locate(&self, position: DVec3) -> Option<CellId> {
        let direction = position.try_normalize()?;
        let mut index = 0;
        loop {
            let site = &self.sites[index as usize];
            let mut best = index;
            let mut score = site.direction.dot(direction);
            for &i in site.neighbors() {
                let dot = self.sites[i as usize].direction.dot(direction);
                if dot > score {
                    best = i;
                    score = dot;
                }
            }
            if best == index {
                return Some(self.id(index));
            }
            index = best;
        }
    }

    /// Current holder, if any. Use [Self::validate] to distinguish invalid cells.
    pub fn occupant(&self, id: CellId) -> Option<RuntimeId> {
        self.site(id)?;
        self.owners.get(&id.index).copied()
    }

    /// Check exactly the cells used for preview, in the supplied order.
    pub fn validate(&self, cells: &[CellId]) -> Result<(), PlacementError> {
        if cells.is_empty() {
            return Err(PlacementError::Empty);
        }
        let mut seen = HashSet::new();
        for &id in cells {
            if self.site(id).is_none() {
                return Err(PlacementError::Invalid(id));
            }
            if !seen.insert(id) {
                return Err(PlacementError::Duplicate(id));
            }
            if let Some(owner) = self.occupant(id) {
                return Err(PlacementError::Occupied(id, owner));
            }
        }
        Ok(())
    }

    /// Revalidate under exclusive access and acquire all cells or none.
    pub fn reserve(&mut self, owner: RuntimeId, cells: &[CellId]) -> Result<(), PlacementError> {
        if self.footprints.contains_key(&owner) {
            return Err(PlacementError::AlreadyPlaced(owner));
        }
        self.validate(cells)?;
        for id in cells {
            self.owners.insert(id.index, owner);
        }
        self.footprints.insert(owner, cells.to_vec());
        self.revision += 1;
        Ok(())
    }

    /// The committed preview in its original order.
    pub fn footprint(&self, owner: RuntimeId) -> Option<&[CellId]> {
        self.footprints.get(&owner).map(Vec::as_slice)
    }

    /// Release the entire footprint. Returns false if already absent.
    pub fn release(&mut self, owner: RuntimeId) -> bool {
        let Some(cells) = self.footprints.remove(&owner) else {
            return false;
        };
        for id in cells {
            self.owners.remove(&id.index);
        }
        self.revision += 1;
        true
    }
}
