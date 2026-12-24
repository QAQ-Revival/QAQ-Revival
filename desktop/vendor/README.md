# Vendored GPUI crates

`gpui` 0.3.0 and `gpui_renderer_d3d11` 0.3.0 as published on crates.io (Apache-2.0), with these additions. Every changed place is marked `QAQR:`.

- `Styled::backdrop_blur(radius)` and `backdrop_saturate(factor)`: a Gaussian blur of what is painted beneath the element, like CSS `backdrop-filter`. Rounded corners, clipping and element opacity apply.
- `Window::paint_gpu(bounds, painter)`: runs application Direct3D 11 code at that place in the paint order. The painter receives a `gpui_renderer_d3d11::GpuFrame`.
- The renderer draws opaque quads above such a surface only after the surface, so a blur never sees what lies on top of it.

To take a new GPUI release, copy the published sources over these folders and reapply the marked changes. Examples and tests are left out.
