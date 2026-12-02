use engine_core::{TypeRegistry, reflection::Field};
use engine_scene::{ObjectId, PropertyValue, Truth};
use serde::{Serialize, de::DeserializeOwned};

type Edit = dyn Fn(&mut Truth<'_>, ObjectId, &Field, &str) -> Result<(), String> + Send + Sync;

/// A codec belongs to a value type and is shared by every field of that type.
pub(crate) struct FieldEditor {
    pub format: fn(&PropertyValue) -> Result<String, String>,
    pub edit: Box<Edit>,
}

pub(crate) fn register_fields(registry: &mut TypeRegistry) {
    registry.register::<String>().insert_metadata(FieldEditor {
        format: |value| value.read::<String>().map_err(|error| error.to_string()),
        edit: Box::new(|truth, id, field, input| {
            truth
                .set_property(id, field.name, &input.to_owned())
                .map_err(|error| error.to_string())
        }),
    });
    register_ron::<bool>(registry, |_| Ok(()));
    register_ron::<i32>(registry, |_| Ok(()));
    register_ron::<u32>(registry, |_| Ok(()));
    register_ron::<i64>(registry, |_| Ok(()));
    register_ron::<u64>(registry, |_| Ok(()));
    register_ron::<f32>(registry, |value| finite(value.is_finite()));
    register_ron::<f64>(registry, |value| finite(value.is_finite()));
    register_ron::<[f32; 3]>(registry, |value| {
        finite(value.iter().all(|part| part.is_finite()))
    });
}

fn finite(valid: bool) -> Result<(), &'static str> {
    valid.then_some(()).ok_or("Enter finite numbers.")
}

pub(crate) fn register_ron<T: Serialize + DeserializeOwned + 'static>(
    registry: &mut TypeRegistry,
    validate: fn(&T) -> Result<(), &'static str>,
) {
    registry.register::<T>().insert_metadata(FieldEditor {
        format: |value| {
            let value = value.read::<T>().map_err(|error| error.to_string())?;
            ron::to_string(&value).map_err(|error| error.to_string())
        },
        edit: Box::new(move |truth, id, field, input| {
            let value: T = ron::from_str(input).map_err(|error| error.to_string())?;
            validate(&value)?;
            if let Some((min, max)) = field.editor.range {
                let value = ron::to_string(&value).map_err(|error| error.to_string())?;
                let numeric = value.parse::<f64>().ok();
                if !numeric.is_some_and(|number| (min..=max).contains(&number)) {
                    return Err(format!("Enter a number from {min} to {max}."));
                }
            }
            truth
                .set_property(id, field.name, &value)
                .map_err(|error| error.to_string())
        }),
    });
}

pub(crate) fn field_editor<'a>(
    registry: &'a TypeRegistry,
    field: &Field,
) -> Option<&'a FieldEditor> {
    registry.get_by_type_id(field.type_id)?.metadata()
}

pub(crate) fn label(field: &Field) -> &'static str {
    field.editor.display_name.unwrap_or(field.name)
}
