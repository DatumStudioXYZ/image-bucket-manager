//! GPU-accelerated Lanczos3 image resizing via `wgpu` compute shaders.
//!
//! Uses a two-pass separable Lanczos3 filter (horizontal pass to `vec4<f32>`,
//! vertical pass to packed `u32` RGBA8) on Metal, Vulkan, or DX12.
//! Automatically initializes once per process and returns `None` if no GPU
//! adapter is available or if an image exceeds device buffer limits.

use bytemuck::{Pod, Zeroable};
use image::RgbaImage;
use std::sync::OnceLock;
use wgpu::util::DeviceExt;

/// Minimum pixel count (`max(src_pixels, dst_pixels)`) before dispatching to the GPU.
/// Below this threshold, CPU SIMD (`fast_image_resize`) is faster due to GPU transfer overhead.
pub const GPU_PIXEL_THRESHOLD: u64 = 256 * 256;

const LANCZOS3_WGSL: &str = r"
struct Params {
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> src_u32: array<u32>;
@group(0) @binding(2) var<storage, read_write> tmp_f32: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> dst_u32: array<u32>;

const PI: f32 = 3.14159265358979323846;
const LANCZOS_A: f32 = 3.0;

fn sinc(x: f32) -> f32 {
    if (abs(x) < 1e-6) {
        return 1.0;
    }
    let px = PI * x;
    return sin(px) / px;
}

fn lanczos3(x: f32) -> f32 {
    let ax = abs(x);
    if (ax >= LANCZOS_A) {
        return 0.0;
    }
    return sinc(ax) * sinc(ax / LANCZOS_A);
}

fn unpack_rgba(p: u32) -> vec4<f32> {
    return vec4<f32>(
        f32(p & 0xFFu),
        f32((p >> 8u) & 0xFFu),
        f32((p >> 16u) & 0xFFu),
        f32((p >> 24u) & 0xFFu),
    );
}

fn pack_rgba(c: vec4<f32>) -> u32 {
    let clamped = clamp(round(c), vec4<f32>(0.0), vec4<f32>(255.0));
    let r = u32(clamped.x);
    let g = u32(clamped.y);
    let b = u32(clamped.z);
    let a = u32(clamped.w);
    return r | (g << 8u) | (b << 16u) | (a << 24u);
}

@compute @workgroup_size(16, 16)
fn horiz_pass(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = gid.x;
    let y = gid.y;
    if (x >= params.dst_w || y >= params.src_h) {
        return;
    }

    let scale = f32(params.src_w) / f32(params.dst_w);
    let filter_scale = max(scale, 1.0);
    let support = LANCZOS_A * filter_scale;
    let center = (f32(x) + 0.5) * scale - 0.5;

    let left = max(i32(floor(center - support)), 0);
    let right = min(i32(ceil(center + support)), i32(params.src_w) - 1);

    var acc = vec4<f32>(0.0);
    var weight_sum = 0.0;
    let row_offset = y * params.src_w;

    for (var sx = left; sx <= right; sx = sx + 1) {
        let dist = (f32(sx) - center) / filter_scale;
        let w = lanczos3(dist);
        if (w != 0.0) {
            let pixel = unpack_rgba(src_u32[row_offset + u32(sx)]);
            acc = acc + pixel * w;
            weight_sum = weight_sum + w;
        }
    }

    let out_val = select(acc, acc / weight_sum, weight_sum > 0.0);
    tmp_f32[y * params.dst_w + x] = out_val;
}

@compute @workgroup_size(16, 16)
fn vert_pass(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = gid.x;
    let y = gid.y;
    if (x >= params.dst_w || y >= params.dst_h) {
        return;
    }

    let scale = f32(params.src_h) / f32(params.dst_h);
    let filter_scale = max(scale, 1.0);
    let support = LANCZOS_A * filter_scale;
    let center = (f32(y) + 0.5) * scale - 0.5;

    let top = max(i32(floor(center - support)), 0);
    let bottom = min(i32(ceil(center + support)), i32(params.src_h) - 1);

    var acc = vec4<f32>(0.0);
    var weight_sum = 0.0;

    for (var sy = top; sy <= bottom; sy = sy + 1) {
        let dist = (f32(sy) - center) / filter_scale;
        let w = lanczos3(dist);
        if (w != 0.0) {
            let pixel = tmp_f32[u32(sy) * params.dst_w + x];
            acc = acc + pixel * w;
            weight_sum = weight_sum + w;
        }
    }

    let out_val = select(acc, acc / weight_sum, weight_sum > 0.0);
    dst_u32[y * params.dst_w + x] = pack_rgba(out_val);
}
";

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct ResizeParams {
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
}

struct GpuResizer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    bind_group_layout: wgpu::BindGroupLayout,
    horiz_pipeline: wgpu::ComputePipeline,
    vert_pipeline: wgpu::ComputePipeline,
    adapter_name: String,
    max_storage_binding_size: u64,
}

static GPU_RESIZER: OnceLock<Option<GpuResizer>> = OnceLock::new();

fn get_gpu_resizer() -> Option<&'static GpuResizer> {
    GPU_RESIZER.get_or_init(GpuResizer::init).as_ref()
}

/// Returns `true` if a GPU compute adapter is available for image resizing.
#[must_use]
pub fn gpu_available() -> bool {
    get_gpu_resizer().is_some()
}

/// Returns a human-readable description of the active resize acceleration backend.
#[must_use]
pub fn acceleration_backend() -> String {
    match get_gpu_resizer() {
        Some(gpu) => format!("gpu ({})", gpu.adapter_name),
        None => "cpu (simd)".to_string(),
    }
}

impl GpuResizer {
    fn init() -> Option<Self> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))?;

        let info = adapter.get_info();
        let adapter_name = format!("{} {:?}", info.name, info.backend);

        let limits = adapter.limits();
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("image-bucket-transcoder-gpu"),
                required_features: wgpu::Features::empty(),
                required_limits: limits,
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))
        .ok()?;

        let max_storage_binding_size = u64::from(device.limits().max_storage_buffer_binding_size);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("lanczos3_resize_shader"),
            source: wgpu::ShaderSource::Wgsl(LANCZOS3_WGSL.into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("lanczos3_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("lanczos3_pipeline_layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let horiz_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("lanczos3_horiz_pipeline"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("horiz_pass"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });

        let vert_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("lanczos3_vert_pipeline"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("vert_pass"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });

        tracing::debug!(adapter = %adapter_name, "Initialized GPU Lanczos3 resizer");

        Some(Self {
            device,
            queue,
            bind_group_layout,
            horiz_pipeline,
            vert_pipeline,
            adapter_name,
            max_storage_binding_size,
        })
    }

    fn resize(&self, src: &RgbaImage, dst_w: u32, dst_h: u32) -> Option<RgbaImage> {
        let src_w = src.width();
        let src_h = src.height();
        if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
            return None;
        }

        let src_bytes = u64::from(src_w) * u64::from(src_h) * 4;
        let tmp_bytes = u64::from(dst_w) * u64::from(src_h) * 16; // vec4<f32>
        let dst_bytes = u64::from(dst_w) * u64::from(dst_h) * 4;

        if src_bytes > self.max_storage_binding_size
            || tmp_bytes > self.max_storage_binding_size
            || dst_bytes > self.max_storage_binding_size
        {
            return None;
        }

        let params = ResizeParams {
            src_w,
            src_h,
            dst_w,
            dst_h,
        };

        let params_buf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("resize_params"),
                contents: bytemuck::bytes_of(&params),
                usage: wgpu::BufferUsages::UNIFORM,
            });

        let src_buf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("resize_src"),
                contents: src.as_raw(),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let tmp_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("resize_tmp"),
            size: tmp_bytes,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });

        let dst_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("resize_dst"),
            size: dst_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });

        let staging_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("resize_staging"),
            size: dst_bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lanczos3_bg"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: src_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: tmp_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: dst_buf.as_entire_binding(),
                },
            ],
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("lanczos3_encoder"),
            });

        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("lanczos3_horiz"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.horiz_pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(dst_w.div_ceil(16), src_h.div_ceil(16), 1);
        }

        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("lanczos3_vert"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.vert_pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(dst_w.div_ceil(16), dst_h.div_ceil(16), 1);
        }

        encoder.copy_buffer_to_buffer(&dst_buf, 0, &staging_buf, 0, dst_bytes);
        self.queue.submit(Some(encoder.finish()));

        let slice = staging_buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv().ok()?.ok()?;

        let data = slice.get_mapped_range().to_vec();
        staging_buf.unmap();

        RgbaImage::from_raw(dst_w, dst_h, data)
    }
}

/// Attempt to resize an `RgbaImage` on the GPU using a Lanczos3 compute shader.
///
/// Returns `None` if no GPU is available or if the image exceeds device buffer limits.
#[must_use]
pub fn try_resize_gpu(src: &RgbaImage, dst_w: u32, dst_h: u32) -> Option<RgbaImage> {
    get_gpu_resizer()?.resize(src, dst_w, dst_h)
}
