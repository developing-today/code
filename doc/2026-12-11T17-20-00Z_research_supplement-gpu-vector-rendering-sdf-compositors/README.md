# Research Supplement: GPU-Accelerated 2D Vector Rendering, SDF Glyphs, and Compute Compositors (Track F: F31-F33)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track F (F31 compute-shader 2D vector pipelines and sort-middle tiling in Vello, F32 multi-channel signed distance fields for resolution-independent glyphs and icons, F33 WebGPU portability and Skia raster-vs-GPU fallback budgets)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID's cross-platform UI and canvas surfaces require crisp zoomable typography, vector diagrams, and smooth 60-120 Hz compositing across desktop and browser hosts:

1. How do compute-shader 2D vector renderers like Vello avoid CPU path tessellation bottlenecks via sort-middle tile binning?
2. Where do multi-channel signed distance fields (MSDF) excel for resolution-independent UI glyphs and vector icons, and where do they fall short compared to analytic coverage or subpixel hinting?
3. How do WebGPU and Skia shape portability, shader compilation latency, and software-fallback strategies for low-power or headless environments?

## 2. Primary Source Findings

### 2.1 Compute-Shader 2D Vector Pipelines (F31)

Vello (Linebender) moves path flattening, coarse tile binning, backdrop computation, and fine per-pixel analytic antialiasing onto GPU compute shaders using a sort-middle architecture (see [linebender/vello Repository](https://github.com/linebender/vello) and [Sort-Middle Architecture for GPU 2D Graphics](https://raphlinus.github.io/rust/graphics/gpu/2020/06/12/sort-middle.html)).

- **Zero CPU tessellation**: Instead of triangulating complex Bezier paths on the CPU every frame, the host encodes compact scene command streams and uploads them to GPU buffers, enabling smooth panning and zooming of dense vector canvases.
- **Prefix-sum tile binning**: Fixed-size screen tiles (e.g., 16x16 pixels) allow each GPU workgroup to evaluate only the path segments intersecting its tile, scaling predictably with overdraw and complex clipping masks.

### 2.2 Multi-Channel Signed Distance Fields (F32)

Single-channel SDF textures round off sharp corners during magnification. Multi-channel signed distance fields (MSDF) encode edge distances across RGB channels and recover the median distance in the fragment shader, preserving sharp corners at arbitrary zoom levels from compact atlas textures (see [Chlumsky/msdfgen Repository](https://github.com/Chlumsky/msdfgen)).

- **Best fit**: Continuously zooming canvas labels, vector icons, and game/diagram HUDs where re-rasterizing glyph atlases per zoom factor causes cache thrashing.
- **Limitations**: At very small UI body sizes (9-13 px) on non-HiDPI displays, MSDF lacks native subpixel LCD hinting and stem darkening, where traditional hinted alpha-mask atlases (or analytic coverage) remain sharper.

### 2.3 WebGPU Portability and Skia Comparison (F33)

WebGPU standardizes modern explicit GPU compute and render pipelines across Vulkan, Metal, Direct3D 12, and browsers (see [W3C WebGPU Specification](https://www.w3.org/TR/webgpu/)). Mature C++ engines like Skia offer battle-tested CPU raster, Ganesh/Graphite GPU backends, and rich color management (see [Skia API Documentation](https://skia.org/docs/user/api/)).

- **Cold-start shader compilation**: Compute-heavy pipelines incur initial WGSL/SPIR-V/MSL compilation cost on first launch; caching compiled pipeline artifacts on native hosts and deferring optional blend shaders keeps startup latency bounded.
- **Graceful fallback**: Systems without compute-capable GPUs (VMs, older integrated graphics, headless CI) still require a deterministic CPU raster fallback path so UI snapshots and accessibility layouts remain testable.

## 3. Comparative Summary

| Approach                            | Zoom Sharpness            | Small-Text Clarity (1x DPI) | CPU Path Cost             | Best Fit in ID                           |
| ----------------------------------- | ------------------------- | --------------------------- | ------------------------- | ---------------------------------------- |
| CPU Raster + Atlas (Skia/tiny-skia) | Re-rasterize per scale    | Excellent (hinted)          | High on complex scenes    | Headless tests, low-spec fallback        |
| MSDF Glyph/Icon Atlas               | Crisp corners at any zoom | Good on HiDPI, softer on 1x | Very low (quads)          | Infinite-canvas labels and vector icons  |
| Compute-Shader 2D (Vello / WebGPU)  | Analytic at any zoom      | High (analytic AA)          | Very low (scene encoding) | Rich vector canvases, native + WebGPU UI |

## 4. Design Takeaways for ID

1. **Keep the scene graph backend-agnostic**: Represent UI and canvas primitives as a declarative retained scene tree that can lower to Vello/WebGPU when compute shaders are available or to a deterministic CPU rasterizer in headless tests.
2. **Split small UI text from zooming canvas text**: Use hinted alpha-mask glyph caches for dense 1x-DPI chrome text and analytic/MSDF rendering for continuously zoomed canvas surfaces.
3. **Track frame-time and damage budgets explicitly**: Combine dirty-region tracking with pre-warmed pipeline caches so idle views consume near-zero GPU power while interactive panning holds 60-120 Hz.

## 5. References

1. [linebender/vello Repository](https://github.com/linebender/vello)
2. [Chlumsky/msdfgen Repository](https://github.com/Chlumsky/msdfgen)
3. [W3C WebGPU Specification](https://www.w3.org/TR/webgpu/)
4. [Skia User API Documentation](https://skia.org/docs/user/api/)
5. [Sort-Middle Architecture for GPU 2D Graphics](https://raphlinus.github.io/rust/graphics/gpu/2020/06/12/sort-middle.html)
   | Approach | Zoom Sharpness | Small-Text Clarity (1x DPI) | CPU Path Cost | Best Fit in ID |
   | --- | --- | --- | --- | --- |
   | CPU Raster + Atlas (Skia/tiny-skia) | Re-rasterize per scale | Excellent (hinted) | High on complex scenes | Headless tests, low-spec fallback |
   | MSDF Glyph/Icon Atlas | Crisp corners at any zoom | Good on HiDPI, softer on 1x | Very low (quads) | Infinite-canvas labels and vector icons |
   | Compute-Shader 2D (Vello / WebGPU) | Analytic at any zoom | High (analytic AA) | Very low (scene encoding) | Rich vector canvases, native + WebGPU UI |
