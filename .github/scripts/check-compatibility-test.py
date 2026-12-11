from pathlib import Path
import runpy
import unittest


violations = runpy.run_path(str(Path(__file__).with_name("check-compatibility.py")))["violations"]


class Compatibility(unittest.TestCase):
    def test_additive_rust_api_and_changed_signature(self):
        before = "pub fn engine::tick(u32)\n"
        additive = before + "pub fn engine::clear()\n"
        breaking = "pub fn engine::tick(u64)\n"
        self.assertTrue(violations(before, additive, "patch", "api"))
        self.assertEqual(violations(before, additive, "minor", "api"), [])
        self.assertTrue(violations(before, breaking, "minor", "api"))
        self.assertEqual(violations(before, breaking, "major", "api"), [])

    def test_adding_an_item_to_an_existing_trait_or_enum_needs_review(self):
        trait = "pub trait engine::Plugin\n"
        enum = "pub enum engine::Mode\n"
        self.assertTrue(violations(trait, trait + "pub fn engine::Plugin::setup()\n", "minor", "api"))
        self.assertTrue(violations(enum, enum + "pub enum variant engine::Mode::New\n", "minor", "api"))

    def test_schema_optional_field_and_renames(self):
        schema = (
            "data.rs::Scene struct\n"
            "data.rs::Scene field name: String\n"
            "data.rs::Shape enum\n"
            "data.rs::Shape variant Circle unit\n"
        )
        optional = schema + "data.rs::Scene optional-field label: Option<String>\n"
        required = schema + "data.rs::Scene field label: String\n"
        self.assertTrue(violations(schema, optional, "patch", "schema"))
        self.assertEqual(violations(schema, optional, "minor", "schema"), [])
        self.assertTrue(violations(schema, required, "minor", "schema"))
        self.assertTrue(violations(schema, schema.replace("name:", "title:"), "minor", "schema"))
        self.assertTrue(violations(schema, schema.replace("Circle", "Sphere"), "minor", "schema"))


if __name__ == "__main__":
    unittest.main()
