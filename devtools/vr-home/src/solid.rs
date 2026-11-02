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

fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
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

/// A mesh on the GPU (host-visible buffers: written once, read by the GPU each frame).
pub struct MeshGpu {
    vbuf: (vk::Buffer, vk::DeviceMemory, u64),
    ibuf: (vk::Buffer, vk::DeviceMemory, u64),
    count: u32,
}

impl MeshGpu {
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
            Some(MeshGpu { vbuf: v, ibuf: i, count: indices.len() as u32 })
        }
    }

    /// Freed; the GPU must be done with it (each frame waits for its work).
    pub fn free(self, gpu: &Gpu) {
        // SAFETY: our own buffers, idle.
        unsafe {
            for b in [self.vbuf, self.ibuf] {
                gpu.device.destroy_buffer(b.0, None);
                gpu.device.free_memory(b.1, None);
            }
        }
    }
}

/// A model to draw: its mesh, its matrix, its turn (for the normals).
pub struct Item<'a> {
    pub mesh: &'a MeshGpu,
    pub matrix: Mat4,
    pub turn: xr::Quaternionf,
}

fn model(p: xr::Posef) -> Mat4 {
    let r = rot(p.orientation);
    let t = p.position;
    [r[0][0], r[0][1], r[0][2], 0.0, r[1][0], r[1][1], r[1][2], 0.0, r[2][0], r[2][1], r[2][2], 0.0, t.x, t.y, t.z, 1.0]
}

fn view(p: xr::Posef) -> Mat4 {
    let r = rot(p.orientation); // columns; the inverse is the transpose
    let t = p.position;
    let d = |c: [f32; 3]| -(c[0] * t.x + c[1] * t.y + c[2] * t.z);
    [
        r[0][0], r[1][0], r[2][0], 0.0, r[0][1], r[1][1], r[2][1], 0.0, r[0][2], r[1][2], r[2][2], 0.0, d(r[0]), d(r[1]),
        d(r[2]), 1.0,
    ]
}

/// OpenXR's field of view as a Vulkan projection (y down, depth 0..1).
fn projection(f: xr::Fovf, near: f32, far: f32) -> Mat4 {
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
            out.0.push(Vertex { pos: p, nrm: n, col });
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
            out.0.push(Vertex { pos: p, nrm: n, col });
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

pub struct Solid {
    pub swap: Swap,
    pub eye_w: u32,
    pub eye_h: u32,
    pass: vk::RenderPass,
    layout: vk::PipelineLayout,
    pipe: vk::Pipeline,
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
        let d = &gpu.device;
        // SAFETY: Vulkan objects of our own on the session's device, destroyed in Drop.
        unsafe {
            let colour_fmt = vk::Format::from_raw(format as i32);
            let depth_fmt = vk::Format::D16_UNORM;
            let atts = [
                vk::AttachmentDescription::default()
                    .format(colour_fmt)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .load_op(vk::AttachmentLoadOp::CLEAR)
                    .store_op(vk::AttachmentStoreOp::STORE)
                    .initial_layout(vk::ImageLayout::UNDEFINED)
                    .final_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL),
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
            let (w, h) = (eye_w * 2, eye_h);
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
            for &img in &swap.images {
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

            // the pipeline
            let module = |code: &[u8]| {
                let words: Vec<u32> = code.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
                d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)
            };
            let (vs, fs) = (module(VERT).ok()?, module(FRAG).ok()?);
            let ranges = [vk::PushConstantRange { stage_flags: vk::ShaderStageFlags::VERTEX, offset: 0, size: 112 }];
            let layout = d.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().push_constant_ranges(&ranges), None).ok()?;
            let name = c"main";
            let stages = [
                vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::VERTEX).module(vs).name(name),
                vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::FRAGMENT).module(fs).name(name),
            ];
            let binds = [vk::VertexInputBindingDescription { binding: 0, stride: 36, input_rate: vk::VertexInputRate::VERTEX }];
            let attrs = [0, 1, 2].map(|i| vk::VertexInputAttributeDescription {
                location: i,
                binding: 0,
                format: vk::Format::R32G32B32_SFLOAT,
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
            let mut s = Solid {
                swap,
                eye_w,
                eye_h,
                pass,
                layout,
                pipe,
                views,
                fbs,
                depth: (dimg, dmem, dview),
                controller: None,
                cmd,
                pool,
                fence,
            };
            s.colours(gpu, c);
            Some(s)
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
    pub fn draw(&mut self, gpu: &Gpu, views: &[xr::View], grips: &[xr::Posef], models: &[Item<'_>]) -> bool {
        if views.len() < 2 || (grips.is_empty() && models.is_empty()) {
            return false;
        }
        let ctl = self.controller.as_ref().filter(|_| !grips.is_empty());
        let ctl_items: Vec<Item<'_>> = ctl
            .map(|m| grips.iter().map(|g| Item { mesh: m, matrix: model(*g), turn: g.orientation }).collect())
            .unwrap_or_default();
        let Ok(index) = self.swap.sc.acquire_image() else { return false };
        if self.swap.sc.wait_image(xr::Duration::INFINITE).is_err() {
            return false;
        }
        let d = &gpu.device;
        // SAFETY: recording and submitting on our own command buffer; the image is ours until released.
        unsafe {
            d.reset_command_buffer(self.cmd, vk::CommandBufferResetFlags::empty()).ok();
            d.begin_command_buffer(self.cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT)).ok();
            let clear = [
                vk::ClearValue { color: vk::ClearColorValue { float32: [0.0; 4] } },
                vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 } },
            ];
            let area = vk::Rect2D { offset: vk::Offset2D { x: 0, y: 0 }, extent: vk::Extent2D { width: self.eye_w * 2, height: self.eye_h } };
            d.cmd_begin_render_pass(
                self.cmd,
                &vk::RenderPassBeginInfo::default().render_pass(self.pass).framebuffer(self.fbs[index as usize]).render_area(area).clear_values(&clear),
                vk::SubpassContents::INLINE,
            );
            d.cmd_bind_pipeline(self.cmd, vk::PipelineBindPoint::GRAPHICS, self.pipe);
            for (eye, v) in views.iter().take(2).enumerate() {
                let x = (eye as u32 * self.eye_w) as f32;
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
                let vp = mul(&projection(v.fov, 0.05, 20.0), &view(v.pose));
                for it in ctl_items.iter().chain(models.iter()) {
                    let mvp = mul(&vp, &it.matrix);
                    let r = rot(it.turn);
                    let mut push = [0f32; 28];
                    push[..16].copy_from_slice(&mvp);
                    for c in 0..3 {
                        push[16 + c * 4..16 + c * 4 + 3].copy_from_slice(&r[c]);
                    }
                    let bytes = std::slice::from_raw_parts(push.as_ptr().cast::<u8>(), 112);
                    d.cmd_push_constants(self.cmd, self.layout, vk::ShaderStageFlags::VERTEX, 0, bytes);
                    d.cmd_bind_vertex_buffers(self.cmd, 0, &[it.mesh.vbuf.0], &[0]);
                    d.cmd_bind_index_buffer(self.cmd, it.mesh.ibuf.0, 0, vk::IndexType::UINT32);
                    d.cmd_draw_indexed(self.cmd, it.mesh.count, 1, 0, 0, 0);
                }
            }
            d.cmd_end_render_pass(self.cmd);
            d.end_command_buffer(self.cmd).ok();
            d.reset_fences(&[self.fence]).ok();
            let cmds = [self.cmd];
            d.queue_submit(gpu.queue, &[vk::SubmitInfo::default().command_buffers(&cmds)], self.fence).ok();
            d.wait_for_fences(&[self.fence], true, u64::MAX).ok();
        }
        self.swap.sc.release_image().ok();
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
            for &f in &self.fbs {
                d.destroy_framebuffer(f, None);
            }
            for &v in &self.views {
                d.destroy_image_view(v, None);
            }
            d.destroy_image_view(self.depth.2, None);
            d.destroy_image(self.depth.0, None);
            d.free_memory(self.depth.1, None);
            d.destroy_pipeline(self.pipe, None);
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_render_pass(self.pass, None);
            d.destroy_fence(self.fence, None);
            d.destroy_command_pool(self.pool, None);
        }
    }
}
