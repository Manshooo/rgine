use super::Document;
use engine_asset::AssetGuid;
use engine_scene::{ObjectId, PrefabInstance, Truth};
use std::collections::{BTreeMap, HashMap, btree_map::Entry};

impl<'r> Document<'r> {
    fn prefab_source(&self, guid: AssetGuid) -> Result<Truth<'r>, String> {
        let path = self.assets.path(guid)?;
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Truth::from_ron(self.truth.registry(), &text)
            .map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn place_prefab(&mut self, guid: AssetGuid) -> Result<(), String> {
        let source = self.prefab_source(guid)?;
        let mut roots = source.objects().filter(|(_, n)| n.parent().is_none());
        let (root, _) = roots.next().ok_or("Prefab source is empty")?;
        if roots.next().is_some()
            || source
                .objects()
                .any(|(_, n)| n.property("placement").is_some())
        {
            return Err("A prefab needs one root and cannot contain nested placements".into());
        }
        let id = ObjectId::new_v4();
        let before = self.truth.journal().len();
        self.truth
            .create_prefab(id, self.selected, PrefabInstance::new(guid, root))
            .map_err(|e| e.to_string())?;
        self.selected = Some(id);
        self.finish_edit(before);
        Ok(())
    }

    pub fn override_prefab(
        &mut self,
        id: ObjectId,
        field: &str,
        input: &str,
    ) -> Result<(), String> {
        let mut placement = self.truth.prefab(id).map_err(|e| e.to_string())?;
        let root = placement.root();
        if input.trim().is_empty() {
            placement.clear_override(root, field);
        } else {
            let source = self.prefab_source(placement.asset())?;
            match field {
                "name" if !input.chars().any(char::is_control) => {
                    placement.set_override(&source, root, field, &input.trim().to_owned())
                }
                "position" => {
                    let position: [f32; 3] = ron::from_str(input).map_err(|e| e.to_string())?;
                    if !position.iter().all(|v| v.is_finite()) {
                        return Err("Expected finite coordinates".into());
                    }
                    placement.set_override(&source, root, field, &position)
                }
                _ => return Err("Invalid prefab override".into()),
            }
            .map_err(|e| e.to_string())?;
        }
        let before = self.truth.journal().len();
        self.truth
            .update_prefab(id, &placement)
            .map_err(|e| e.to_string())?;
        self.finish_edit(before);
        Ok(())
    }

    /// Map expanded children back to their selectable placement in the authoring hierarchy.
    pub fn resolved(&self) -> Result<(Truth<'r>, HashMap<ObjectId, ObjectId>), String> {
        let mut sources = BTreeMap::new();
        let mut owners = HashMap::new();
        for (id, _) in self
            .truth
            .objects()
            .filter(|(_, n)| n.property("placement").is_some())
        {
            let placement = self.truth.prefab(id).map_err(|e| e.to_string())?;
            let source = match sources.entry(placement.asset()) {
                Entry::Occupied(e) => e.into_mut(),
                Entry::Vacant(e) => e.insert(self.prefab_source(placement.asset())?),
            };
            for (child, _) in source.objects() {
                owners.insert(placement.node_id(id, child), id);
            }
        }
        let truth = self
            .truth
            .resolve_prefabs(|guid| sources.get(&guid))
            .map_err(|e| e.to_string())?;
        Ok((truth, owners))
    }

    pub fn snapshot(&self) -> Result<String, String> {
        self.project.snapshot(&self.resolved()?.0, &self.assets)
    }
}
