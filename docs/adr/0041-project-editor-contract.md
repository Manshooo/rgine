# ADR 0041: Project registries and Play processes

- Status: Accepted
- Date: 2026-12-02
- Issue: [#193](https://github.com/Manshooo/rgine/issues/193)

Open a version-one project.ron to select its initial scene, component schemas and Play executable. Opening a scene finds its nearest enclosing project.ron. Standalone scenes use the shared engine registry. Project components attach to level nodes as a map keyed by stable project-defined names. Each field has a typed default. The Inspector uses that metadata for creation and validation. Truth owns the entire attachment as one journalled property and retains object IDs and asset GUIDs.

On explicit Play, compile the current in-memory scene to a temporary CompiledScene<ProjectNode>. Launch the project's native executable directly in its project directory with configured arguments followed by the snapshot path. The game owns its window, ECS world, input, scheduling and rendering. Stop terminates that process and releases the snapshot. Each launch gets a fresh snapshot. Release games can use the scene wire types with authoring disabled.

This process boundary permits different native game systems in one editor without loading project code into the editor process. Build the game executable before Play. Treat Play as running local project code. Project registry changes take effect on reopening the manifest.
