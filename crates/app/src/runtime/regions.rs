use std::collections::BTreeMap;

use super::{RuntimeId, RuntimeObjects};
use crate::GameTime;

/// Game-owned simulation of one region. Both modes operate on the same state.
pub trait Region<E> {
    /// Run one detailed tick, including the tick at a completion boundary.
    fn detailed(&mut self, tick: u64);

    /// Apply the equivalent aggregate change over (after, through].
    fn interval(&mut self, after: u64, through: u64);

    /// Predict the first state-dependent completion in (after, through], e.g.
    /// when a factory will fill its warehouse. Predictions are recomputed after
    /// each boundary. Use [`Regions::schedule`] for work with a known deadline.
    /// Scheduled events win ties, followed by predictions in region creation order.
    fn next_completion(&self, _after: u64, _through: u64) -> Option<(u64, E)> {
        None
    }
}

/// One detailed region and any number of distant regions on one game clock.
/// Synchronize with [`Self::advance_to`] before changing views or saving.
pub struct Regions<R, E> {
    pub(super) objects: RuntimeObjects<R>,
    pub(super) active: RuntimeId,
    pub(super) tick: u64,
    pub(super) pending: BTreeMap<u64, Vec<(RuntimeId, E)>>,
    pub(super) dispatching: bool,
}

impl<R, E> Regions<R, E> {
    /// Start at tick zero with a single detailed region in a fresh namespace.
    pub fn new(root: u64, first: R) -> Self {
        let mut objects = RuntimeObjects::new(root);
        let active = objects.insert(first);
        Self {
            objects,
            active,
            tick: 0,
            pending: BTreeMap::new(),
            dispatching: false,
        }
    }

    /// Add a distant region initialized at the current tick.
    pub fn add(&mut self, region: R) -> RuntimeId {
        self.objects.insert(region)
    }

    /// The body whose region receives detailed updates.
    pub fn active(&self) -> RuntimeId {
        self.active
    }

    /// Last tick processed by all regions, including during a completion callback.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Read a region without loading its view.
    pub fn get(&self, id: RuntimeId) -> Option<&R> {
        self.objects.get(id)
    }

    /// Change a region at the current simulation boundary.
    pub fn get_mut(&mut self, id: RuntimeId) -> Option<&mut R> {
        self.objects.get_mut(id)
    }

    /// Visit all regions in creation order.
    pub fn iter(&self) -> impl Iterator<Item = (RuntimeId, &R)> {
        self.objects.iter()
    }

    /// Switch modes at a synchronized boundary without consuming a tick.
    pub fn switch_to(&mut self, id: RuntimeId, now: GameTime) -> Result<(), &'static str> {
        if self.tick != now.tick || self.dispatching {
            return Err("advance regions through the current tick before switching views");
        }
        if self.get(id).is_none() {
            return Err("unknown region");
        }
        self.active = id;
        Ok(())
    }

    /// Publish a completion for a future game tick. Ties preserve insertion order.
    /// A callback can schedule further work inside the interval being processed.
    pub fn schedule(&mut self, id: RuntimeId, tick: u64, event: E) -> Result<(), &'static str> {
        if tick <= self.tick {
            return Err("completion must be in the future");
        }
        if self.get(id).is_none() {
            return Err("unknown region");
        }
        self.pending.entry(tick).or_default().push((id, event));
        Ok(())
    }

    /// Inspect pending completions in delivery order, for example during validation.
    pub fn pending(&self) -> impl Iterator<Item = (u64, RuntimeId, &E)> {
        self.pending
            .iter()
            .flat_map(|(&tick, events)| events.iter().map(move |(id, event)| (tick, *id, event)))
    }
}

impl<R: Region<E>, E> Regions<R, E> {
    /// Catch up to the shared clock. Split at each due tick so completion handlers
    /// can change rates, inventory and future work before the next interval.
    /// Repeating a completed tick is a no-op. Reentrant advances are rejected.
    pub fn advance_to(
        &mut self,
        now: GameTime,
        mut complete: impl FnMut(&mut Self, RuntimeId, E),
    ) -> Result<(), &'static str> {
        if self.dispatching || now.tick < self.tick {
            return Err("cannot reenter or rewind region simulation");
        }
        let mut predicted = Vec::new();
        while self.tick < now.tick {
            let mut end = self
                .pending
                .first_key_value()
                .map_or(now.tick, |(&due, _)| due.min(now.tick));
            // Query before mutating any region. An earlier boundary can
            // invalidate every later prediction, including in other regions.
            for (id, region) in self.iter() {
                if let Some((due, event)) = region.next_completion(self.tick, end) {
                    if due <= self.tick || due > end {
                        return Err("predicted completion outside the requested interval");
                    }
                    if due < end {
                        predicted.clear();
                        end = due;
                    }
                    predicted.push((id, event));
                }
            }
            for (&id, region) in &mut self.objects.records {
                if id == self.active {
                    for tick in self.tick + 1..=end {
                        region.detailed(tick);
                    }
                } else {
                    region.interval(self.tick, end);
                }
            }
            self.tick = end;
            let scheduled = self.pending.remove(&end).unwrap_or_default();
            self.dispatching = true;
            for (id, event) in scheduled.into_iter().chain(predicted.drain(..)) {
                complete(self, id, event);
            }
            self.dispatching = false;
        }
        Ok(())
    }
}
