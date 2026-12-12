//! Simulation identities independent of disposable ECS views.

use engine_ecs::Component;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::reference::FrameId;

mod checkpoint;
mod regions;

pub use regions::{Region, Regions};

/// Stable reference to a simulated object. Attach a copy to each view entity.
#[derive(
    Component, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct RuntimeId {
    root: u64,
    serial: u64,
}

impl RuntimeId {
    /// Use this object's identity as a frame name when it carries attachments.
    pub fn frame(self) -> FrameId {
        FrameId {
            root: self.root,
            local: self.serial,
        }
    }
}

/// Authoritative records for one root. Keep this store alive across view
/// changes. Use one store per root and a fresh root for an unrelated world.
/// A record can contain a local pose, a surface cell or other game state.
pub struct RuntimeObjects<T> {
    root: u64,
    last: u64,
    records: BTreeMap<RuntimeId, T>,
}

impl<T> RuntimeObjects<T> {
    /// Start a world with the chosen root namespace.
    pub fn new(root: u64) -> Self {
        Self {
            root,
            last: 0,
            records: BTreeMap::new(),
        }
    }

    /// Allocate once at simulation spawn, including for compiled scene nodes.
    /// Rebuilding a view reuses the existing ID.
    pub fn insert(&mut self, record: T) -> RuntimeId {
        self.last = self.last.checked_add(1).expect("runtime IDs exhausted");
        let id = RuntimeId {
            root: self.root,
            serial: self.last,
        };
        self.records.insert(id, record);
        id
    }

    /// Resolve a live object even when it has no view.
    pub fn get(&self, id: RuntimeId) -> Option<&T> {
        self.records.get(&id)
    }

    /// Update the authoritative record.
    pub fn get_mut(&mut self, id: RuntimeId) -> Option<&mut T> {
        self.records.get_mut(&id)
    }

    /// Permanently retire this identity. Despawning a view does not call this.
    pub fn remove(&mut self, id: RuntimeId) -> Option<T> {
        self.records.remove(&id)
    }

    /// Visit live records in spawn order, for example to rebuild a view.
    pub fn iter(&self) -> impl Iterator<Item = (RuntimeId, &T)> {
        self.records.iter().map(|(&id, record)| (id, record))
    }
}
