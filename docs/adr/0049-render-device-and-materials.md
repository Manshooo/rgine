# ADR 0049. Device lifetime, storage arrays and environment lighting

- Status: Accepted
- Date: 2026-12-12
- Issues: [#56](https://github.com/Manshooo/rgine/issues/56), [#57](https://github.com/Manshooo/rgine/issues/57), [#58](https://github.com/Manshooo/rgine/issues/58), [#70](https://github.com/Manshooo/rgine/issues/70)

## Context

A native window can disappear while the adapter and device are still usable.
The scene registry already owns the CPU data needed to rebuild GPU objects.
The resource table also needs to accommodate different indexing capabilities
for sampled materials and compute passes.

## Decision

### Native windows

The platform owns the event loop's display connection independently of each
window. The graphics instance can retain the connection. Native invalidation
synchronously drops the pending source, surface and drawable's window reference.
Repeated invalidation is safe. The next redraw attaches the new surface when
the retained adapter supports its formats. If creation or compatibility fails,
or the device loss callback has fired, the renderer opens a replacement device.
It copies lighting, skybox state and active shader sources. Meshes and environment
data upload again from the CPU registry. External GPU handles survive compatible
reattachment only. Callers can check the return value of `attach_surface`.

### Material and storage indexing

Opaque instancing follows the [shader catalogue](../ARCHITECTURE.md#shader-variants).
Storage compute kernels have separate keys and are requested explicitly through
`Drawable::new_with_storage_arrays`. Either kind can be omitted. Each kernel
binds four distinct resources at group 0 binding 0 and fill parameters at
group 1 binding 0. The X lane selects the resource, Y selects the word or
column and Z selects the row. Workgroups are 4 × 64 × 1. The dispatch rejects
sizes that exceed the device workgroup count or storage binding size.

| Key | Resource contract | Required features in addition to STORAGE_RESOURCE_BINDING_ARRAY |
| --- | --- | --- |
| Buffers | Equal-sized vertex or index buffers, read/write u32 words | BUFFER_BINDING_ARRAY and SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING |
| Textures | Equal-sized RGBA8Unorm 2D views, one level, write only | TEXTURE_BINDING_ARRAY and STORAGE_TEXTURE_ARRAY_NON_UNIFORM_INDEXING |

The compute stage requires four array slots. The material arrays use a separate
fragment-stage budget. A missing feature or limit leaves that compute key out
of the device catalogue. Check `supports_storage_array` before scheduling it.
The existing individual upload operations remain available.

### Reflections

The scene registry retains a linear RGB environment in half precision. The
table creates a filterable RGBA16Float cube and a trilinear sampler in group 3.
Six square faces at every mip are ordered +X, −X, +Y, −Y, +Z, −Z. A complete
chain spans perceptual roughness from zero to one. Applications can supply
prefiltered faces or generate them during preparation using GGX importance
sampling. The shader evaluates the reflected view direction and combines
the chosen radiance with the integrated BRDF approximation and material F0.
A one-level placeholder selects the previous ambient term. This preserves
the default scene and avoids another shader variant.

## Consequences

The scene and compute catalogues use seven of eight shader variants. The
optional reflection map costs CPU storage and a GPU upload on replacement.
The reflection map is independent of the procedural skybox. Applications
own the choice of environment. The additive API is recorded in the 0.1.1
compatibility snapshots. No project schema changes are required.
