//! Extract the wire-facing declarations from the production Serde models.

use std::{collections::BTreeMap, error::Error, fs, path::Path};

use quote::ToTokens;
use syn::{Attribute, Field, Fields, Type, visit::Visit};

const SOURCES: &[(&str, &[&str])] = &[
    (
        "crates/scene/src/primitive.rs",
        &["PrimitiveShape", "PrimitiveSpawn"],
    ),
    ("crates/asset/src/lib.rs", &["Sidecar"]),
    ("crates/asset/src/package_rules.rs", &["PackageRules"]),
    (
        "crates/engine-cli/src/new_project.rs",
        &[
            "ProjectManifest",
            "EditorManifest",
            "EditorPlay",
            "EditorTool",
        ],
    ),
    ("crates/engine-cli/src/sdk.rs", &["Manifest"]),
    (
        "apps/editor/src/project.rs",
        &["Manifest", "Project", "Launch", "PlayLaunch"],
    ),
    (
        "crates/scene/src/truth/persistence.rs",
        &[
            "SCENE_VERSION",
            "SceneFile",
            "SavedObject",
            "SavedType",
            "SceneV1",
            "ObjectV1",
        ],
    ),
    (
        "crates/scene/src/compiled.rs",
        &[
            "COMPILED_SCENE_VERSION",
            "SceneNodeId",
            "CompiledScene",
            "CompiledNode",
        ],
    ),
    (
        "crates/scene/src/project.rs",
        &[
            "ProjectValue",
            "ProjectFields",
            "ProjectComponents",
            "ProjectNode",
            "NodeSystems",
            "CameraSettings",
            "LightSettings",
            "MaterialSettings",
            "Body",
            "BoxCollider",
            "PlayNode",
            "PlayPrimitive",
            "ProjectCollider",
            "ColliderGeometry",
        ],
    ),
];

pub fn print() -> Result<(), Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for &(path, names) in SOURCES {
        let mut schema = Schema {
            names,
            items: BTreeMap::new(),
        };
        schema.visit_file(&syn::parse_file(&fs::read_to_string(root.join(path))?)?);
        for &name in names {
            let declarations = schema
                .items
                .get(name)
                .ok_or_else(|| format!("{path}: missing schema declaration {name}"))?;
            for declaration in declarations {
                println!("{path}::{name} {declaration}");
            }
        }
    }
    Ok(())
}

struct Schema<'a> {
    names: &'a [&'a str],
    items: BTreeMap<String, Vec<String>>,
}

impl Schema<'_> {
    fn store(&mut self, name: &syn::Ident, declarations: impl FnOnce() -> Vec<String>) {
        let name = name.to_string();
        if self.names.contains(&name.as_str()) {
            assert!(
                !self.items.contains_key(&name),
                "duplicate schema declaration {name}"
            );
            self.items.insert(name, declarations());
        }
    }
}

impl<'ast> Visit<'ast> for Schema<'_> {
    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        self.store(&item.ident, || {
            let mut declarations = vec![format!(
                "struct {}{}",
                item.generics.to_token_stream(),
                serde_attributes(&item.attrs)
            )];
            match &item.fields {
                Fields::Named(fields) => {
                    declarations.push("named".into());
                    declarations.extend(fields.named.iter().filter_map(field));
                }
                fields => declarations.push(format!("tuple {}", tuple_shape(fields))),
            }
            declarations
        });
    }

    fn visit_item_enum(&mut self, item: &'ast syn::ItemEnum) {
        self.store(&item.ident, || {
            let mut declarations = vec![format!(
                "enum {}{}",
                item.generics.to_token_stream(),
                serde_attributes(&item.attrs)
            )];
            for variant in &item.variants {
                if skipped(&variant.attrs) {
                    continue;
                }
                let discriminant = variant
                    .discriminant
                    .as_ref()
                    .map(|(_, value)| value.to_token_stream().to_string())
                    .unwrap_or_default();
                declarations.push(format!(
                    "variant {} {}{} {discriminant}",
                    variant.ident,
                    tuple_shape(&variant.fields),
                    serde_attributes(&variant.attrs)
                ));
            }
            declarations
        });
    }

    fn visit_item_const(&mut self, item: &'ast syn::ItemConst) {
        self.store(&item.ident, || {
            vec![format!("constant {}", item.expr.to_token_stream())]
        });
    }

    fn visit_item_type(&mut self, item: &'ast syn::ItemType) {
        self.store(&item.ident, || {
            vec![format!("alias {}", item.ty.to_token_stream())]
        });
    }
}

fn tuple_shape(fields: &Fields) -> String {
    let members: Vec<_> = fields.iter().filter_map(field).collect();
    match fields {
        Fields::Named(_) => format!("{{{}}}", members.join(", ")),
        Fields::Unnamed(_) => format!("({})", members.join(", ")),
        Fields::Unit => "unit".into(),
    }
}

fn field(field: &Field) -> Option<String> {
    if skipped(&field.attrs) {
        return None;
    }
    let ty = field.ty.to_token_stream();
    let attrs = serde_attributes(&field.attrs);
    Some(match &field.ident {
        Some(name) => {
            let optional = matches!(&field.ty, Type::Path(path)
                if path.path.segments.last().is_some_and(|segment| segment.ident == "Option"))
                || has_attribute(&field.attrs, "default");
            let label = if optional { "optional-field" } else { "field" };
            format!("{label} {name}: {ty}{attrs}")
        }
        None => format!("{ty}{attrs}"),
    })
}

fn serde_attributes(attrs: &[Attribute]) -> String {
    attrs
        .iter()
        .filter(|attr| attr.path().is_ident("serde"))
        .map(|attr| format!(" {}", attr.to_token_stream()))
        .collect()
}

fn skipped(attrs: &[Attribute]) -> bool {
    has_attribute(attrs, "skip")
}

fn has_attribute(attrs: &[Attribute], name: &str) -> bool {
    use syn::{Meta, Token, punctuated::Punctuated};
    attrs
        .iter()
        .filter(|attr| attr.path().is_ident("serde"))
        .any(|attr| {
            attr.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .is_ok_and(|args| args.iter().any(|arg| arg.path().is_ident(name)))
        })
}
