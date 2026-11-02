//! The controllers as solids: a mesh of our own (an abstraction of a controller: a rounded handle, the face under the
//! thumb, a ring ahead of the hand), lit, in the palette, drawn with Vulkan into a projection layer of its own with
//! alpha (clear around them) and a depth buffer. Only while a controller shows; at 60% of the eyes' resolution, which
//! is plenty for something this size.

use crate::floor::Colours;
use crate::gpu::{Gpu, Swap};
use ash::vk;
use openxr as xr;

const VERT: &[u8] = include_bytes!("../shaders/solid.vert.spv");
const FRAG: &[u8] = include_bytes!("../shaders/solid.frag.spv");
pub const SCALE: f32 = 0.6;

use crate::models::Vertex;

pub type Mat4 = [f32; 16]; // column-major

pub fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut m = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            m[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    m
}

/// A pose's turn as three columns.
fn rot(q: xr::Quaternionf) -> [[f32; 3]; 3] {
    let (x, y, z, w) = (q.x, q.y, q.z, q.w);
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
        [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
        [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

/// A model's matrix: its points moved so `centre` is at the pose, scaled by `scale`, turned and placed by the pose.
pub fn model_matrix(pose: xr::Posef, scale: f32, centre: [f32; 3]) -> Mat4 {
    let st = [
        scale, 0.0, 0.0, 0.0, 0.0, scale, 0.0, 0.0, 0.0, 0.0, scale, 0.0, -scale * centre[0], -scale * centre[1],
        -scale * centre[2], 1.0,
    ];
    mul(&model(pose), &st)
}

/// A picture on the GPU, sampled by the solids' shader (its mip levels made by blits), and its descriptor set.
struct Texture {
    image: vk::Image,
    mem: vk::DeviceMemory,
    view: vk::ImageView,
    set: vk::DescriptorSet,
    pool: vk::DescriptorPool,
}

impl Texture {
    fn free(&self, gpu: &Gpu) {
        // SAFETY: our own objects, idle.
        unsafe {
            gpu.device.free_descriptor_sets(self.pool, &[self.set]).ok();
            gpu.device.destroy_image_view(self.view, None);
            gpu.device.destroy_image(self.image, None);
            gpu.device.free_memory(self.mem, None);
        }
    }
}

/// A mesh on the GPU (host-visible buffers: written once, read by the GPU each frame), drawn in runs, each with its
/// picture (an index into `textures`) or plain.
pub struct MeshGpu {
    vbuf: (vk::Buffer, vk::DeviceMemory, u64),
    ibuf: (vk::Buffer, vk::DeviceMemory, u64),
    parts: Vec<(u32, u32, Option<usize>)>,
    textures: Vec<Texture>,
}

impl MeshGpu {
    /// A model read from a file (models.rs), its pictures with it.
    pub fn upload_mesh(gpu: &Gpu, solid: &Solid, mesh: &crate::models::Mesh) -> Option<MeshGpu> {
        let mut m = MeshGpu::upload(gpu, &mesh.vertices, &mesh.indices)?;
        let mut slot = Vec::new();
        for img in &mesh.images {
            match solid.texture(gpu, img) {
                Some(t) => {
                    slot.push(Some(m.textures.len()));
                    m.textures.push(t);
                }
                None => {
                    eprintln!("carbonian-vr-home: a {}x{} picture not on the GPU", img.w, img.h);
                    slot.push(None);
                }
            }
        }
        m.parts = mesh.parts.iter().map(|p| (p.first, p.count, p.image.and_then(|i| slot[i]))).collect();
        Some(m)
    }

    pub fn upload(gpu: &Gpu, vertices: &[Vertex], indices: &[u32]) -> Option<MeshGpu> {
        // SAFETY: plain old data viewed as bytes.
        unsafe {
            let vb = std::slice::from_raw_parts(vertices.as_ptr().cast::<u8>(), std::mem::size_of_val(vertices));
            let ib = std::slice::from_raw_parts(indices.as_ptr().cast::<u8>(), indices.len() * 4);
            let v = host_buffer(gpu, vb, vk::BufferUsageFlags::VERTEX_BUFFER)?;
            let Some(i) = host_buffer(gpu, ib, vk::BufferUsageFlags::INDEX_BUFFER) else {
                gpu.device.destroy_buffer(v.0, None);
                gpu.device.free_memory(v.1, None);
                return None;
            };
            Some(MeshGpu { vbuf: v, ibuf: i, parts: vec![(0, indices.len() as u32, None)], textures: Vec::new() })
        }
    }

    /// Freed; the GPU must be done with it (each frame waits for its work).
    pub fn free(self, gpu: &Gpu) {
        for t in &self.textures {
            t.free(gpu);
        }
        // SAFETY: our own buffers, idle.
        unsafe {
            for b in [self.vbuf, self.ibuf] {
                gpu.device.destroy_buffer(b.0, None);
                gpu.device.free_memory(b.1, None);
            }
        }
    }
}

/// A model to draw: its mesh, its matrix, its turn (for the normals), its light: `[0, 0, 0, 0]` the room's (from
/// above and over the shoulder), `[.., .., .., 1]` none (it glows: its colours as they are), `[x, y, z, 2]` from that
/// way only (a sun's: the side away dark), `[v, 3]` a star seen along v (from the eyes to its middle: its limb
/// darker and redder, its middle white-hot), `[v * k, 4]` its halo (a shell k times as big, added over), `[l * k, 5]`
/// an atmosphere (a shell k times as big as its planet, lit from l: blue by day, orange at dusk, added over).
pub struct Item<'a> {
    pub mesh: &'a MeshGpu,
    pub matrix: Mat4,
    pub turn: xr::Quaternionf,
    pub light: [f32; 4],
    /// A halo's: how far the star is, in star radii (its edge seen in perspective), first; an atmosphere's: the
    /// way it is seen (from the eyes to its middle). In the turn's spare slots.
    pub extra: [f32; 3],
}

fn model(p: xr::Posef) -> Mat4 {
    let r = rot(p.orientation);
    let t = p.position;
    [r[0][0], r[0][1], r[0][2], 0.0, r[1][0], r[1][1], r[1][2], 0.0, r[2][0], r[2][1], r[2][2], 0.0, t.x, t.y, t.z, 1.0]
}

pub fn view(p: xr::Posef) -> Mat4 {
    let r = rot(p.orientation); // columns; the inverse is the transpose
    let t = p.position;
    let d = |c: [f32; 3]| -(c[0] * t.x + c[1] * t.y + c[2] * t.z);
    [
        r[0][0], r[1][0], r[2][0], 0.0, r[0][1], r[1][1], r[2][1], 0.0, r[0][2], r[1][2], r[2][2], 0.0, d(r[0]), d(r[1]),
        d(r[2]), 1.0,
    ]
}

/// OpenXR's field of view as a Vulkan projection (y down, depth 0..1).
pub fn projection(f: xr::Fovf, near: f32, far: f32) -> Mat4 {
    let (l, r, u, d) = (f.angle_left.tan(), f.angle_right.tan(), f.angle_up.tan(), f.angle_down.tan());
    let (w, h) = (r - l, d - u);
    let mut m = [0.0; 16];
    m[0] = 2.0 / w;
    m[8] = (r + l) / w;
    m[5] = 2.0 / h;
    m[9] = (u + d) / h;
    m[10] = -far / (far - near);
    m[14] = -(far * near) / (far - near);
    m[11] = -1.0;
    m
}

fn linear(c: [u8; 3]) -> [f32; 3] {
    c.map(|v| (f32::from(v) / 255.0).powf(2.2))
}

/// A surface of revolution about `axis` through `centre`: `r(s)` the radius at s in 0..1 along `length`.
fn revolve(
    out: &mut (Vec<Vertex>, Vec<u32>),
    centre: [f32; 3],
    axis: [f32; 3],
    length: f32,
    r: impl Fn(f32) -> f32,
    col: [f32; 3],
) {
    let (rings, segs) = (24, 32);
    let a = norm(axis);
    let side = norm(cross(a, if a[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] }));
    let up = cross(side, a);
    let point = |s: f32, phi: f32| {
        let rad = r(s);
        let along = (s - 0.5) * length;
        [0, 1, 2].map(|i| centre[i] + a[i] * along + (side[i] * phi.cos() + up[i] * phi.sin()) * rad)
    };
    let base = out.0.len() as u32;
    for i in 0..=rings {
        let s = i as f32 / rings as f32;
        for j in 0..=segs {
            let phi = j as f32 / segs as f32 * std::f32::consts::TAU;
            let p = point(s, phi);
            // the normal from the neighbours (numerically: the profile is any function)
            let (ds, dp) = (1e-3, 1e-3);
            let ts = sub(point((s + ds).min(1.0), phi), point((s - ds).max(0.0), phi));
            let tp = sub(point(s, phi + dp), point(s, phi - dp));
            let mut n = norm(cross(tp, ts));
            if n == [0.0; 3] {
                n = if s < 0.5 { [-a[0], -a[1], -a[2]] } else { a };
            }
            out.0.push(Vertex { pos: p, nrm: n, col, uv: [0.0, 0.0] });
        }
    }
    for i in 0..rings {
        for j in 0..segs {
            let k = base + (i * (segs + 1) + j) as u32;
            let n = k + segs as u32 + 1;
            out.1.extend_from_slice(&[k, n, k + 1, k + 1, n, n + 1]);
        }
    }
}

fn torus(out: &mut (Vec<Vertex>, Vec<u32>), centre: [f32; 3], normal: [f32; 3], big: f32, small: f32, col: [f32; 3]) {
    let (rings, segs) = (48, 12);
    let a = norm(normal);
    let side = norm(cross(a, if a[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] }));
    let up = cross(a, side);
    let base = out.0.len() as u32;
    for i in 0..=rings {
        let th = i as f32 / rings as f32 * std::f32::consts::TAU;
        let dir = [0, 1, 2].map(|k| side[k] * th.cos() + up[k] * th.sin());
        for j in 0..=segs {
            let ph = j as f32 / segs as f32 * std::f32::consts::TAU;
            let n = [0, 1, 2].map(|k| dir[k] * ph.cos() + a[k] * ph.sin());
            let p = [0, 1, 2].map(|k| centre[k] + dir[k] * big + n[k] * small);
            out.0.push(Vertex { pos: p, nrm: n, col, uv: [0.0, 0.0] });
        }
    }
    for i in 0..rings {
        for j in 0..segs {
            let k = base + (i * (segs + 1) + j) as u32;
            let n = k + segs as u32 + 1;
            out.1.extend_from_slice(&[k, n, k + 1, k + 1, n, n + 1]);
        }
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: [f32; 3]) -> [f32; 3] {
    let n = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if n < 1e-9 { [0.0; 3] } else { [a[0] / n, a[1] / n, a[2] / n] }
}

/// The controller in the grip's frame (metres; -Z forward, +Y up): the handle along Z, the face where the thumb
/// rests on top of its front, the ring around the face, in its plane.
fn mesh(c: &Colours) -> (Vec<Vertex>, Vec<u32>) {
    let mut m = (Vec::new(), Vec::new());
    let body = linear(c.line);
    let face = linear(c.text);
    let ring = linear(c.accent);
    // a rounded bar: a superellipse profile, a little fuller at the front
    revolve(&mut m, [0.0, -0.004, 0.012], [0.0, -0.25, 1.0], 0.105, |s| {
        let e = (2.0 * s - 1.0).abs();
        0.0175 * (1.0 - e.powi(4)).max(0.0).powf(0.25) * (1.0 - 0.15 * s)
    }, body);
    // the thumb's face: a flat round cap on top of the front
    revolve(&mut m, [0.0, 0.012, -0.03], [0.0, 1.0, 0.25], 0.014, |s| {
        let e = (2.0 * s - 1.0).abs();
        0.024 * (1.0 - e.powi(6)).max(0.0).powf(1.0 / 6.0)
    }, face);
    // the ring in the face's plane, at its height, around it and reaching past its front (as the hand sees it)
    let axis = norm([0.0, 1.0, 0.25]);
    let at = [0, 1, 2].map(|i| [0.0, 0.012, -0.03][i] + axis[i] * 0.005 + [0.0, 0.0, -0.012][i]);
    torus(&mut m, at, axis, 0.036, 0.005, ring);
    m
}

/// Two layers of solids: the front one (the controllers, a model in hand: over the panels) and the back one (the
/// scene's pinned models, the decorations: a moon underfoot, a planet; under the panels), each its own swapchain,
/// one depth buffer between them (drawn one after the other).
pub struct Solid {
    /// A picture of the back layer (the scene) as the left eye sees it, wanted: written there as PNG (over black).
    pub shot: Option<std::path::PathBuf>,
    bgra: bool,
    /// The colour behind the solids (clear in the headset's layers; a window's background).
    pub clear: [f32; 4],
    /// The headset's swapchains (none for a window: its images are given, Solid::for_window).
    pub swap: Option<Swap>,
    pub back_swap: Option<Swap>,
    images: Vec<vk::Image>,
    back_images: Vec<vk::Image>,
    width: u32,
    back_views: Vec<vk::ImageView>,
    back_fbs: Vec<vk::Framebuffer>,
    pub eye_w: u32,
    pub eye_h: u32,
    pass: vk::RenderPass,
    layout: vk::PipelineLayout,
    pipe: vk::Pipeline,
    /// The same, added over what is drawn (no depth written): a star's halo.
    pipe_glow: vk::Pipeline,
    set_layout: vk::DescriptorSetLayout,
    set_pool: vk::DescriptorPool,
    sampler: vk::Sampler,
    white: Option<Texture>,
    views: Vec<vk::ImageView>,
    fbs: Vec<vk::Framebuffer>,
    depth: (vk::Image, vk::DeviceMemory, vk::ImageView),
    controller: Option<MeshGpu>,
    cmd: vk::CommandBuffer,
    pool: vk::CommandPool,
    fence: vk::Fence,
}

fn memory(gpu: &Gpu, req: vk::MemoryRequirements, want: vk::MemoryPropertyFlags) -> Option<vk::DeviceMemory> {
    // SAFETY: queries and an allocation on our device.
    unsafe {
        let props = gpu.instance.get_physical_device_memory_properties(gpu.physical);
        let index = (0..props.memory_type_count).find(|&i| {
            req.memory_type_bits & (1 << i) != 0 && props.memory_types[i as usize].property_flags.contains(want)
        })?;
        gpu.device
            .allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(index), None)
            .ok()
    }
}

fn host_buffer(gpu: &Gpu, bytes: &[u8], usage: vk::BufferUsageFlags) -> Option<(vk::Buffer, vk::DeviceMemory, u64)> {
    // SAFETY: a buffer of our own, filled through its mapping.
    unsafe {
        let size = bytes.len() as u64;
        let b = gpu.device.create_buffer(&vk::BufferCreateInfo::default().size(size).usage(usage), None).ok()?;
        let mem = memory(
            gpu,
            gpu.device.get_buffer_memory_requirements(b),
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        )?;
        gpu.device.bind_buffer_memory(b, mem, 0).ok()?;
        let p = gpu.device.map_memory(mem, 0, size, vk::MemoryMapFlags::empty()).ok()?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p.cast(), bytes.len());
        gpu.device.unmap_memory(mem);
        Some((b, mem, size))
    }
}

impl Solid {
    /// For views of `eye_w` x `eye_h` (the recommended size, scaled), side by side in one swapchain image.
    pub fn new(gpu: &Gpu, session: &xr::Session<xr::Vulkan>, format: u32, eye_w: u32, eye_h: u32, c: &Colours) -> Option<Solid> {
        let swap = Gpu::swapchain(session, format, eye_w * 2, eye_h)?;
        let back_swap = Gpu::swapchain(session, format, eye_w * 2, eye_h)?;
        let (front, back) = (swap.images.clone(), back_swap.images.clone());
        Solid::build(gpu, format, eye_w * 2, eye_w, eye_h, front, back, Some((swap, back_swap)), c)
    }

    /// For a window (carbonian-view3d): its swapchain's images, one view filling them, presented after; drawn with
    /// draw_view.
    pub fn for_window(gpu: &Gpu, format: u32, w: u32, h: u32, images: Vec<vk::Image>, c: &Colours) -> Option<Solid> {
        Solid::build(gpu, format, w, w, h, images, Vec::new(), None, c)
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        gpu: &Gpu,
        format: u32,
        width: u32,
        eye_w: u32,
        eye_h: u32,
        front: Vec<vk::Image>,
        back: Vec<vk::Image>,
        swaps: Option<(Swap, Swap)>,
        c: &Colours,
    ) -> Option<Solid> {
        let window = swaps.is_none();
        let d = &gpu.device;
        // SAFETY: Vulkan objects of our own on the session's device, destroyed in Drop.
        unsafe {
            let colour_fmt = vk::Format::from_raw(format as i32);
            let depth_fmt = vk::Format::D32_SFLOAT; // 32 bits: a ground to the horizon and a hand near the eyes
            let atts = [
                vk::AttachmentDescription::default()
                    .format(colour_fmt)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .load_op(vk::AttachmentLoadOp::CLEAR)
                    .store_op(vk::AttachmentStoreOp::STORE)
                    .initial_layout(vk::ImageLayout::UNDEFINED)
                    .final_layout(if window { vk::ImageLayout::PRESENT_SRC_KHR } else { vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL }),
                vk::AttachmentDescription::default()
                    .format(depth_fmt)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .load_op(vk::AttachmentLoadOp::CLEAR)
                    .store_op(vk::AttachmentStoreOp::DONT_CARE)
                    .initial_layout(vk::ImageLayout::UNDEFINED)
                    .final_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL),
            ];
            let cref = [vk::AttachmentReference { attachment: 0, layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL }];
            let dref = vk::AttachmentReference { attachment: 1, layout: vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL };
            let sub = [vk::SubpassDescription::default()
                .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
                .color_attachments(&cref)
                .depth_stencil_attachment(&dref)];
            let pass = d.create_render_pass(&vk::RenderPassCreateInfo::default().attachments(&atts).subpasses(&sub), None).ok()?;

            // the depth buffer, as big as the image
            let (w, h) = (width, eye_h);
            let dimg = d
                .create_image(
                    &vk::ImageCreateInfo::default()
                        .image_type(vk::ImageType::TYPE_2D)
                        .format(depth_fmt)
                        .extent(vk::Extent3D { width: w, height: h, depth: 1 })
                        .mip_levels(1)
                        .array_layers(1)
                        .samples(vk::SampleCountFlags::TYPE_1)
                        .usage(vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT),
                    None,
                )
                .ok()?;
            let dmem = memory(gpu, d.get_image_memory_requirements(dimg), vk::MemoryPropertyFlags::DEVICE_LOCAL)?;
            d.bind_image_memory(dimg, dmem, 0).ok()?;
            let view_of = |img, fmt, aspect| {
                d.create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(img)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(fmt)
                        .subresource_range(vk::ImageSubresourceRange::default().aspect_mask(aspect).level_count(1).layer_count(1)),
                    None,
                )
            };
            let dview = view_of(dimg, depth_fmt, vk::ImageAspectFlags::DEPTH).ok()?;
            let mut views = Vec::new();
            let mut fbs = Vec::new();
            for &img in &front {
                let v = view_of(img, colour_fmt, vk::ImageAspectFlags::COLOR).ok()?;
                let at = [v, dview];
                fbs.push(
                    d.create_framebuffer(
                        &vk::FramebufferCreateInfo::default().render_pass(pass).attachments(&at).width(w).height(h).layers(1),
                        None,
                    )
                    .ok()?,
                );
                views.push(v);
            }
            let mut back_views = Vec::new();
            let mut back_fbs = Vec::new();
            for &img in &back {
                let v = view_of(img, colour_fmt, vk::ImageAspectFlags::COLOR).ok()?;
                let at = [v, dview];
                back_fbs.push(
                    d.create_framebuffer(
                        &vk::FramebufferCreateInfo::default().render_pass(pass).attachments(&at).width(w).height(h).layers(1),
                        None,
                    )
                    .ok()?,
                );
                back_views.push(v);
            }

            // the pipeline
            let module = |code: &[u8]| {
                let words: Vec<u32> = code.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
                d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)
            };
            let (vs, fs) = (module(VERT).ok()?, module(FRAG).ok()?);
            let ranges = [vk::PushConstantRange {
                stage_flags: vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                offset: 0,
                size: 128,
            }];
            // the picture: one sampled image, a set each
            let binding = [vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)];
            let set_layout = d.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&binding), None).ok()?;
            let sizes = [vk::DescriptorPoolSize { ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER, descriptor_count: 1024 }];
            let set_pool = d
                .create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default()
                        .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET)
                        .max_sets(1024)
                        .pool_sizes(&sizes),
                    None,
                )
                .ok()?;
            let sampler = d
                .create_sampler(
                    &vk::SamplerCreateInfo::default()
                        .mag_filter(vk::Filter::LINEAR)
                        .min_filter(vk::Filter::LINEAR)
                        .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                        .address_mode_u(vk::SamplerAddressMode::REPEAT)
                        .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .max_lod(vk::LOD_CLAMP_NONE),
                    None,
                )
                .ok()?;
            let set_layouts = [set_layout];
            let layout = d
                .create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&set_layouts).push_constant_ranges(&ranges), None)
                .ok()?;
            let name = c"main";
            let stages = [
                vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::VERTEX).module(vs).name(name),
                vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::FRAGMENT).module(fs).name(name),
            ];
            let binds = [vk::VertexInputBindingDescription { binding: 0, stride: 44, input_rate: vk::VertexInputRate::VERTEX }];
            let attrs = [0, 1, 2, 3].map(|i| vk::VertexInputAttributeDescription {
                location: i,
                binding: 0,
                format: if i == 3 { vk::Format::R32G32_SFLOAT } else { vk::Format::R32G32B32_SFLOAT },
                offset: i * 12,
            });
            let vi = vk::PipelineVertexInputStateCreateInfo::default().vertex_binding_descriptions(&binds).vertex_attribute_descriptions(&attrs);
            let ia = vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
            let vp = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
            let rs = vk::PipelineRasterizationStateCreateInfo::default()
                .polygon_mode(vk::PolygonMode::FILL)
                .cull_mode(vk::CullModeFlags::NONE)
                .line_width(1.0);
            let ms = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1);
            let ds = vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(true)
                .depth_write_enable(true)
                .depth_compare_op(vk::CompareOp::LESS);
            let blend = [vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::RGBA)];
            let cb = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend);
            let dyns = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
            let dy = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dyns);
            let info = vk::GraphicsPipelineCreateInfo::default()
                .stages(&stages)
                .vertex_input_state(&vi)
                .input_assembly_state(&ia)
                .viewport_state(&vp)
                .rasterization_state(&rs)
                .multisample_state(&ms)
                .depth_stencil_state(&ds)
                .color_blend_state(&cb)
                .dynamic_state(&dy)
                .layout(layout)
                .render_pass(pass);
            let pipe = d.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None).ok()?[0];
            // the halo's: its colour added (premultiplied, as the layer is), its alpha over; the depth only read
            let ds_glow = vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(true)
                .depth_write_enable(false)
                .depth_compare_op(vk::CompareOp::LESS);
            let blend_glow = [vk::PipelineColorBlendAttachmentState::default()
                .blend_enable(true)
                .src_color_blend_factor(vk::BlendFactor::ONE)
                .dst_color_blend_factor(vk::BlendFactor::ONE)
                .color_blend_op(vk::BlendOp::ADD)
                .src_alpha_blend_factor(vk::BlendFactor::ONE)
                .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .alpha_blend_op(vk::BlendOp::ADD)
                .color_write_mask(vk::ColorComponentFlags::RGBA)];
            let cb_glow = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_glow);
            let info_glow = info.depth_stencil_state(&ds_glow).color_blend_state(&cb_glow);
            let pipe_glow = d.create_graphics_pipelines(vk::PipelineCache::null(), &[info_glow], None).ok()?[0];
            d.destroy_shader_module(vs, None);
            d.destroy_shader_module(fs, None);

            let pool = d
                .create_command_pool(
                    &vk::CommandPoolCreateInfo::default()
                        .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
                        .queue_family_index(gpu.queue_family),
                    None,
                )
                .ok()?;
            let cmd = d
                .allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default().command_pool(pool).level(vk::CommandBufferLevel::PRIMARY).command_buffer_count(1),
                )
                .ok()?[0];
            let fence = d.create_fence(&vk::FenceCreateInfo::default(), None).ok()?;
            let (swap, back_swap) = match swaps {
                Some((a, b)) => (Some(a), Some(b)),
                None => (None, None),
            };
            let mut s = Solid {
                shot: None,
                bgra: format == 50 || format == 44, // VK_FORMAT_B8G8R8A8_SRGB, _UNORM
                clear: [0.0; 4],
                swap,
                back_swap,
                images: front,
                back_images: back,
                width,
                back_views,
                back_fbs,
                eye_w,
                eye_h,
                pass,
                layout,
                pipe,
                pipe_glow,
                set_layout,
                set_pool,
                sampler,
                white: None,
                views,
                fbs,
                depth: (dimg, dmem, dview),
                controller: None,
                cmd,
                pool,
                fence,
            };
            s.colours(gpu, c);
            s.white = s.texture(gpu, &crate::models::Image { w: 1, h: 1, rgba: vec![255; 4] });
            s.white.as_ref()?;
            Some(s)
        }
    }

    /// A picture on the GPU: through a staging buffer into level 0, the smaller levels blitted from it, ready to sample.
    fn texture(&self, gpu: &Gpu, img: &crate::models::Image) -> Option<Texture> {
        let d = &gpu.device;
        let levels = 32 - img.w.max(img.h).leading_zeros();
        let fmt = vk::Format::R8G8B8A8_SRGB;
        // SAFETY: objects of our own; the work waited for before the staging buffer goes.
        unsafe {
            let (sbuf, smem, _) = host_buffer(gpu, &img.rgba, vk::BufferUsageFlags::TRANSFER_SRC)?;
            let done = |ok: Option<Texture>| {
                d.destroy_buffer(sbuf, None);
                d.free_memory(smem, None);
                ok
            };
            let Ok(image) = d.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(fmt)
                    .extent(vk::Extent3D { width: img.w, height: img.h, depth: 1 })
                    .mip_levels(levels)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .usage(vk::ImageUsageFlags::TRANSFER_SRC | vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED),
                None,
            ) else {
                return done(None);
            };
            let Some(mem) = memory(gpu, d.get_image_memory_requirements(image), vk::MemoryPropertyFlags::DEVICE_LOCAL) else {
                d.destroy_image(image, None);
                return done(None);
            };
            d.bind_image_memory(image, mem, 0).ok();
            let range = |base: u32, count: u32| {
                vk::ImageSubresourceRange::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .base_mip_level(base)
                    .level_count(count)
                    .layer_count(1)
            };
            let barrier = |level: u32, from: vk::ImageLayout, to: vk::ImageLayout, src: vk::AccessFlags, dst: vk::AccessFlags| {
                vk::ImageMemoryBarrier::default()
                    .image(image)
                    .subresource_range(range(level, 1))
                    .old_layout(from)
                    .new_layout(to)
                    .src_access_mask(src)
                    .dst_access_mask(dst)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            };
            let Ok(pool) = d.create_command_pool(&vk::CommandPoolCreateInfo::default().queue_family_index(gpu.queue_family), None) else {
                d.destroy_image(image, None);
                d.free_memory(mem, None);
                return done(None);
            };
            let cmd = d
                .allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default().command_pool(pool).level(vk::CommandBufferLevel::PRIMARY).command_buffer_count(1),
                )
                .ok()
                .map(|v| v[0]);
            let ok = cmd.is_some_and(|cmd| {
                d.begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT)).ok();
                let all = vk::ImageMemoryBarrier::default()
                    .image(image)
                    .subresource_range(range(0, levels))
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED);
                let stage = |a, b, bar: &[vk::ImageMemoryBarrier]| {
                    d.cmd_pipeline_barrier(cmd, a, b, vk::DependencyFlags::empty(), &[], &[], bar);
                };
                stage(vk::PipelineStageFlags::TOP_OF_PIPE, vk::PipelineStageFlags::TRANSFER, &[all]);
                let layers = vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).layer_count(1);
                d.cmd_copy_buffer_to_image(cmd, sbuf, image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &[vk::BufferImageCopy::default()
                    .image_subresource(layers)
                    .image_extent(vk::Extent3D { width: img.w, height: img.h, depth: 1 })]);
                let (mut w, mut h) = (img.w as i32, img.h as i32);
                for l in 1..levels {
                    stage(vk::PipelineStageFlags::TRANSFER, vk::PipelineStageFlags::TRANSFER, &[barrier(
                        l - 1,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                        vk::AccessFlags::TRANSFER_WRITE,
                        vk::AccessFlags::TRANSFER_READ,
                    )]);
                    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
                    d.cmd_blit_image(
                        cmd,
                        image,
                        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                        image,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        &[vk::ImageBlit::default()
                            .src_subresource(layers.mip_level(l - 1))
                            .src_offsets([vk::Offset3D::default(), vk::Offset3D { x: w, y: h, z: 1 }])
                            .dst_subresource(layers.mip_level(l))
                            .dst_offsets([vk::Offset3D::default(), vk::Offset3D { x: nw, y: nh, z: 1 }])],
                        vk::Filter::LINEAR,
                    );
                    stage(vk::PipelineStageFlags::TRANSFER, vk::PipelineStageFlags::FRAGMENT_SHADER, &[barrier(
                        l - 1,
                        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                        vk::AccessFlags::TRANSFER_READ,
                        vk::AccessFlags::SHADER_READ,
                    )]);
                    (w, h) = (nw, nh);
                }
                stage(vk::PipelineStageFlags::TRANSFER, vk::PipelineStageFlags::FRAGMENT_SHADER, &[barrier(
                    levels - 1,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::AccessFlags::TRANSFER_WRITE,
                    vk::AccessFlags::SHADER_READ,
                )]);
                d.end_command_buffer(cmd).ok();
                let Ok(fence) = d.create_fence(&vk::FenceCreateInfo::default(), None) else { return false };
                let cmds = [cmd];
                let sent = d.queue_submit(gpu.queue, &[vk::SubmitInfo::default().command_buffers(&cmds)], fence).is_ok();
                let waited = sent && d.wait_for_fences(&[fence], true, u64::MAX).is_ok();
                d.destroy_fence(fence, None);
                waited
            });
            d.destroy_command_pool(pool, None);
            let view = if ok {
                d.create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(fmt)
                        .subresource_range(range(0, levels)),
                    None,
                )
                .ok()
            } else {
                None
            };
            let layouts = [self.set_layout];
            let set = view.and_then(|_| {
                d.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(self.set_pool).set_layouts(&layouts))
                    .ok()
                    .map(|v| v[0])
            });
            let (Some(view), Some(set)) = (view, set) else {
                if let Some(v) = view {
                    d.destroy_image_view(v, None);
                }
                d.destroy_image(image, None);
                d.free_memory(mem, None);
                return done(None);
            };
            let info = [vk::DescriptorImageInfo { sampler: self.sampler, image_view: view, image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL }];
            d.update_descriptor_sets(
                &[vk::WriteDescriptorSet::default()
                    .dst_set(set)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .image_info(&info)],
                &[],
            );
            done(Some(Texture { image, mem, view, set, pool: self.set_pool }))
        }
    }

    /// The controller's mesh again, in these colours.
    pub fn colours(&mut self, gpu: &Gpu, c: &Colours) {
        let (v, i) = mesh(c);
        if let Some(old) = self.controller.take() {
            old.free(gpu);
        }
        self.controller = MeshGpu::upload(gpu, &v, &i);
    }

    /// The controllers (grip poses) and the models seen from each eye, into the next image; false: nothing drawn.
    /// Into the back layer's swapchain when `back` (no controllers there).
    pub fn draw(&mut self, gpu: &Gpu, views: &[xr::View], grips: &[xr::Posef], models: &[Item<'_>], back: bool) -> bool {
        if views.len() < 2 || (grips.is_empty() && models.is_empty()) {
            return false;
        }
        let Some(sc) = (if back { self.back_swap.as_mut() } else { self.swap.as_mut() }).map(|s| &mut s.sc) else { return false };
        let Ok(index) = sc.acquire_image() else { return false };
        if sc.wait_image(xr::Duration::INFINITE).is_err() {
            return false;
        }
        // each eye: its projection and view, its half of the image
        let specs: Vec<(Mat4, u32)> =
            views.iter().take(2).enumerate().map(|(eye, v)| (mul(&projection(v.fov, 0.05, 1000.0), &view(v.pose)), eye as u32 * self.eye_w)).collect();
        self.render(gpu, index, back, &specs, grips, models, None);
        let sc = if back { self.back_swap.as_mut() } else { self.swap.as_mut() };
        if let Some(s) = sc {
            s.sc.release_image().ok();
        }
        true
    }

    /// A window's frame: the models seen through `vp` (projection times view), into its image `index`, the work
    /// waiting on `acquired` and signalling `done` (for the present).
    pub fn draw_view(&mut self, gpu: &Gpu, index: u32, vp: Mat4, models: &[Item<'_>], acquired: vk::Semaphore, done: vk::Semaphore) -> bool {
        self.render(gpu, index, false, &[(vp, 0)], &[], models, Some((acquired, done)))
    }

    /// Recorded and submitted (and waited for): the controllers at `grips` and the models, from each of `specs`
    /// (a projection times view, and where its viewport starts across the image).
    #[allow(clippy::too_many_arguments)]
    fn render(
        &mut self,
        gpu: &Gpu,
        index: u32,
        back: bool,
        specs: &[(Mat4, u32)],
        grips: &[xr::Posef],
        models: &[Item<'_>],
        sems: Option<(vk::Semaphore, vk::Semaphore)>,
    ) -> bool {
        let ctl = self.controller.as_ref().filter(|_| !grips.is_empty());
        let ctl_items: Vec<Item<'_>> = ctl
            .map(|m| grips.iter().map(|g| Item { mesh: m, matrix: model(*g), turn: g.orientation, light: [0.0; 4], extra: [0.0; 3] }).collect())
            .unwrap_or_default();
        let d = &gpu.device;
        let Some(white) = self.white.as_ref().map(|w| w.set) else { return false };
        // SAFETY: recording and submitting on our own command buffer; the image is ours until released.
        unsafe {
            d.reset_command_buffer(self.cmd, vk::CommandBufferResetFlags::empty()).ok();
            d.begin_command_buffer(self.cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT)).ok();
            let clear = [
                vk::ClearValue { color: vk::ClearColorValue { float32: self.clear } },
                vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 } },
            ];
            let area = vk::Rect2D { offset: vk::Offset2D { x: 0, y: 0 }, extent: vk::Extent2D { width: self.width, height: self.eye_h } };
            d.cmd_begin_render_pass(
                self.cmd,
                &vk::RenderPassBeginInfo::default().render_pass(self.pass).framebuffer(if back { self.back_fbs[index as usize] } else { self.fbs[index as usize] }).render_area(area).clear_values(&clear),
                vk::SubpassContents::INLINE,
            );
            for &(vp, x0) in specs {
                let x = x0 as f32;
                d.cmd_set_viewport(self.cmd, 0, &[vk::Viewport {
                    x,
                    y: 0.0,
                    width: self.eye_w as f32,
                    height: self.eye_h as f32,
                    min_depth: 0.0,
                    max_depth: 1.0,
                }]);
                d.cmd_set_scissor(self.cmd, 0, &[vk::Rect2D {
                    offset: vk::Offset2D { x: x as i32, y: 0 },
                    extent: vk::Extent2D { width: self.eye_w, height: self.eye_h },
                }]);
                // the solids, then the halos over them (light.w 4)
                let all: Vec<&Item<'_>> = ctl_items.iter().chain(models.iter()).collect();
                let halo = |it: &&&Item<'_>| it.light[3] > 3.5;
                let solids = all.iter().filter(|it| !halo(it));
                let halos: Vec<_> = all.iter().filter(halo).collect();
                d.cmd_bind_pipeline(self.cmd, vk::PipelineBindPoint::GRAPHICS, self.pipe);
                for (k, it) in solids.chain(halos.iter().copied()).enumerate() {
                    if k == all.len() - halos.len() {
                        d.cmd_bind_pipeline(self.cmd, vk::PipelineBindPoint::GRAPHICS, self.pipe_glow);
                    }
                    let mvp = mul(&vp, &it.matrix);
                    let r = rot(it.turn);
                    let mut push = [0f32; 32];
                    push[..16].copy_from_slice(&mvp);
                    for c in 0..3 {
                        push[16 + c * 4..16 + c * 4 + 3].copy_from_slice(&r[c]);
                    }
                    push[28..32].copy_from_slice(&it.light);
                    push[19] = it.extra[0]; // rot0.w, rot1.w, rot2.w: free
                    push[23] = it.extra[1];
                    push[27] = it.extra[2];
                    let bytes = std::slice::from_raw_parts(push.as_ptr().cast::<u8>(), 128);
                    d.cmd_push_constants(self.cmd, self.layout, vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT, 0, bytes);
                    d.cmd_bind_vertex_buffers(self.cmd, 0, &[it.mesh.vbuf.0], &[0]);
                    d.cmd_bind_index_buffer(self.cmd, it.mesh.ibuf.0, 0, vk::IndexType::UINT32);
                    for &(first, count, tex) in &it.mesh.parts {
                        let set = tex.and_then(|i| it.mesh.textures.get(i)).map_or(white, |t| t.set);
                        d.cmd_bind_descriptor_sets(self.cmd, vk::PipelineBindPoint::GRAPHICS, self.layout, 0, &[set], &[]);
                        d.cmd_draw_indexed(self.cmd, count, 1, first, 0, 0);
                    }
                }
            }
            d.cmd_end_render_pass(self.cmd);
            // the picture asked for: the left eye's half copied out (and the image back as the runtime wants it)
            let images = if back { &self.back_images } else { &self.images };
            let image = images[index as usize];
            // the layout the image ends the pass in: the headset's layers keep it as an attachment, a window presents it
            let fin = if self.swap.is_none() { vk::ImageLayout::PRESENT_SRC_KHR } else { vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL };
            let shot_buf = if (back || self.swap.is_none()) && self.shot.is_some() {
                host_buffer(gpu, &vec![0u8; (self.eye_w * self.eye_h * 4) as usize], vk::BufferUsageFlags::TRANSFER_DST)
            } else {
                None
            };
            if let Some((buf, _, _)) = shot_buf {
                let range = vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(1);
                let bar = |from, to, src, dst| {
                    vk::ImageMemoryBarrier::default()
                        .image(image)
                        .subresource_range(range)
                        .old_layout(from)
                        .new_layout(to)
                        .src_access_mask(src)
                        .dst_access_mask(dst)
                        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                };
                d.cmd_pipeline_barrier(self.cmd, vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT, vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(), &[], &[], &[bar(fin,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL, vk::AccessFlags::COLOR_ATTACHMENT_WRITE, vk::AccessFlags::TRANSFER_READ)]);
                d.cmd_copy_image_to_buffer(self.cmd, image, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, buf, &[vk::BufferImageCopy::default()
                    .image_subresource(vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).layer_count(1))
                    .image_extent(vk::Extent3D { width: self.eye_w, height: self.eye_h, depth: 1 })]);
                d.cmd_pipeline_barrier(self.cmd, vk::PipelineStageFlags::TRANSFER, vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                    vk::DependencyFlags::empty(), &[], &[], &[bar(vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    fin, vk::AccessFlags::TRANSFER_READ, vk::AccessFlags::COLOR_ATTACHMENT_WRITE)]);
            }
            d.end_command_buffer(self.cmd).ok();
            d.reset_fences(&[self.fence]).ok();
            let cmds = [self.cmd];
            let (waits, signals) = sems.map_or((Vec::new(), Vec::new()), |(a, b)| (vec![a], vec![b]));
            let stages = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
            let submit = vk::SubmitInfo::default()
                .command_buffers(&cmds)
                .wait_semaphores(&waits)
                .wait_dst_stage_mask(&stages[..waits.len()])
                .signal_semaphores(&signals);
            d.queue_submit(gpu.queue, &[submit], self.fence).ok();
            d.wait_for_fences(&[self.fence], true, u64::MAX).ok();
            if let (Some((buf, mem, size)), Some(path)) = (shot_buf, self.shot.take()) {
                if let Ok(ptr) = d.map_memory(mem, 0, size, vk::MemoryMapFlags::empty()) {
                    let px = std::slice::from_raw_parts(ptr.cast::<u8>(), size as usize);
                    // premultiplied over black: the colours as they are, opaque; RGB order
                    let rgb: Vec<u8> = px
                        .chunks_exact(4)
                        .flat_map(|c| if self.bgra { [c[2], c[1], c[0]] } else { [c[0], c[1], c[2]] })
                        .collect();
                    d.unmap_memory(mem);
                    let (w, h) = (self.eye_w, self.eye_h);
                    std::thread::spawn(move || {
                        let ok = std::fs::File::create(&path).ok().and_then(|f| {
                            let mut e = png::Encoder::new(std::io::BufWriter::new(f), w, h);
                            e.set_color(png::ColorType::Rgb);
                            e.write_header().ok()?.write_image_data(&rgb).ok()
                        });
                        eprintln!("carbonian-vr-home: picture {}{}", path.display(), if ok.is_some() { "" } else { ": not written" });
                    });
                }
                d.destroy_buffer(buf, None);
                d.free_memory(mem, None);
            }
        }
        true
    }

    pub fn destroy(&mut self, gpu: &Gpu) {
        let d = &gpu.device;
        // SAFETY: our own objects, the device idle first.
        unsafe {
            d.device_wait_idle().ok();
            if let Some(m) = self.controller.take() {
                m.free(gpu);
            }
            if let Some(t) = self.white.take() {
                t.free(gpu);
            }
            d.destroy_sampler(self.sampler, None);
            d.destroy_descriptor_pool(self.set_pool, None);
            d.destroy_descriptor_set_layout(self.set_layout, None);
            for &f in self.fbs.iter().chain(&self.back_fbs) {
                d.destroy_framebuffer(f, None);
            }
            for &v in self.views.iter().chain(&self.back_views) {
                d.destroy_image_view(v, None);
            }
            d.destroy_image_view(self.depth.2, None);
            d.destroy_image(self.depth.0, None);
            d.free_memory(self.depth.1, None);
            d.destroy_pipeline(self.pipe, None);
            d.destroy_pipeline(self.pipe_glow, None);
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_render_pass(self.pass, None);
            d.destroy_fence(self.fence, None);
            d.destroy_command_pool(self.pool, None);
        }
    }
}
