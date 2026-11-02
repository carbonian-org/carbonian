//! Pixels into OpenXR swapchain images: a host-visible staging buffer, a copy, the image back in
//! `COLOR_ATTACHMENT_OPTIMAL` as OpenXR's Vulkan binding wants. Nothing is drawn: the runtime composites the quads.

use ash::vk::{self, Handle};
use openxr as xr;

pub struct Gpu {
    pub instance: ash::Instance,
    pub physical: vk::PhysicalDevice,
    pub device: ash::Device,
    pub queue_family: u32,
    pub queue: vk::Queue,
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    fence: vk::Fence,
    staging: vk::Buffer,
    staging_mem: vk::DeviceMemory,
    staging_ptr: *mut u8,
    staging_size: u64,
    /// VK_KHR_external_memory_fd, where the device has it: images shared with OpenGL (the video, gl.rs).
    pub mem_fd: Option<ash::khr::external_memory_fd::Device>,
    /// Dmabufs can be imported (VK_EXT_external_memory_dma_buf, _image_drm_format_modifier, _queue_family_foreign).
    pub dmabuf: bool,
}

/// A dmabuf of another program as a Vulkan image (its memory imported, kept while the program keeps the buffer).
pub struct Imported {
    pub image: vk::Image,
    memory: vk::DeviceMemory,
    pub width: u32,
    pub height: u32,
    pub format: vk::Format,
}

/// An image whose memory OpenGL also has (an opaque fd): libmpv draws a video frame into it, we copy it on.
pub struct Shared {
    pub image: vk::Image,
    memory: vk::DeviceMemory,
    pub size: u64,
    pub width: u32,
    pub height: u32,
}

impl std::fmt::Debug for Gpu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Gpu")
    }
}

/// A swapchain and its images.
pub struct Swap {
    pub sc: xr::Swapchain<xr::Vulkan>,
    pub images: Vec<vk::Image>,
    pub width: u32,
    pub height: u32,
    pub ready: bool,
}

impl Gpu {
    /// The Vulkan instance and device the session needs, made through the runtime (xrCreateVulkan*KHR).
    pub fn new(xr_instance: &xr::Instance, system: xr::SystemId) -> Result<Gpu, String> {
        xr_instance.graphics_requirements::<xr::Vulkan>(system).map_err(|e| format!("Vulkan requirements: {e}"))?;
        // SAFETY: Vulkan objects made through the runtime, kept for the process's life.
        unsafe {
            let entry = ash::Entry::load().map_err(|e| format!("no Vulkan loader: {e}"))?;
            let app = vk::ApplicationInfo::default().api_version(vk::make_api_version(0, 1, 1, 0));
            #[allow(clippy::missing_transmute_annotations)]
            let raw = xr_instance
                .create_vulkan_instance(
                    system,
                    std::mem::transmute(entry.static_fn().get_instance_proc_addr),
                    std::ptr::from_ref(&vk::InstanceCreateInfo::default().application_info(&app)).cast(),
                )
                .map_err(|e| format!("XR Vulkan instance: {e}"))?
                .map_err(|e| format!("Vulkan instance: {}", vk::Result::from_raw(e)))?;
            let instance = ash::Instance::load(entry.static_fn(), vk::Instance::from_raw(raw as _));
            let physical = vk::PhysicalDevice::from_raw(
                xr_instance
                    .vulkan_graphics_device(system, instance.handle().as_raw() as _)
                    .map_err(|e| format!("XR Vulkan device: {e}"))? as _,
            );
            let queue_family = instance
                .get_physical_device_queue_family_properties(physical)
                .iter()
                .position(|q| q.queue_flags.contains(vk::QueueFlags::GRAPHICS))
                .ok_or("no graphics queue")? as u32;
            let prio = [0.5];
            let queues = [vk::DeviceQueueCreateInfo::default().queue_family_index(queue_family).queue_priorities(&prio)];
            let available = instance.enumerate_device_extension_properties(physical).unwrap_or_default();
            let has = |name: &std::ffi::CStr| available.iter().any(|e| e.extension_name_as_c_str().is_ok_and(|n| n == name));
            let has_mem_fd = has(ash::khr::external_memory_fd::NAME);
            // dmabufs of other programs (the panels' GPU apps, zero copy): imported with their layout (modifier)
            let dmabuf_names = [
                ash::ext::external_memory_dma_buf::NAME,
                ash::ext::image_drm_format_modifier::NAME,
                ash::ext::queue_family_foreign::NAME,
                ash::khr::image_format_list::NAME,
            ];
            let has_dmabuf = has_mem_fd && dmabuf_names.iter().all(|n| has(n));
            let mut ext_list: Vec<*const std::ffi::c_char> = Vec::new();
            if has_mem_fd {
                ext_list.push(ash::khr::external_memory_fd::NAME.as_ptr());
            }
            if has_dmabuf {
                ext_list.extend(dmabuf_names.iter().map(|n| n.as_ptr()));
            }
            eprintln!("carbonian-vr-home: Vulkan: memory fds {has_mem_fd}, dmabuf import {has_dmabuf}");
            #[allow(clippy::missing_transmute_annotations)]
            let raw_dev = xr_instance
                .create_vulkan_device(
                    system,
                    std::mem::transmute(entry.static_fn().get_instance_proc_addr),
                    physical.as_raw() as _,
                    std::ptr::from_ref(&vk::DeviceCreateInfo::default().queue_create_infos(&queues).enabled_extension_names(&ext_list)).cast(),
                )
                .map_err(|e| format!("XR Vulkan device: {e}"))?
                .map_err(|e| format!("Vulkan device: {}", vk::Result::from_raw(e)))?;
            let device = ash::Device::load(instance.fp_v1_0(), vk::Device::from_raw(raw_dev as _));
            let queue = device.get_device_queue(queue_family, 0);
            let mut gpu = Gpu::from_device(instance, physical, device, queue_family, queue)?;
            gpu.mem_fd = has_mem_fd.then(|| ash::khr::external_memory_fd::Device::new(&gpu.instance, &gpu.device));
            gpu.dmabuf = has_dmabuf;
            Ok(gpu)
        }
    }

    /// Around a Vulkan device made elsewhere (a window's: carbonian-view3d), its command buffer and fence made here;
    /// no sharing with OpenGL, no dmabufs.
    pub fn from_device(
        instance: ash::Instance,
        physical: vk::PhysicalDevice,
        device: ash::Device,
        queue_family: u32,
        queue: vk::Queue,
    ) -> Result<Gpu, String> {
        // SAFETY: objects of our own on that device.
        unsafe {
            let pool = device
                .create_command_pool(
                    &vk::CommandPoolCreateInfo::default()
                        .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
                        .queue_family_index(queue_family),
                    None,
                )
                .map_err(|e| e.to_string())?;
            let cmd = device
                .allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default()
                        .command_pool(pool)
                        .level(vk::CommandBufferLevel::PRIMARY)
                        .command_buffer_count(1),
                )
                .map_err(|e| e.to_string())?[0];
            let fence = device.create_fence(&vk::FenceCreateInfo::default(), None).map_err(|e| e.to_string())?;
            Ok(Gpu {
                mem_fd: None,
                dmabuf: false,
                instance,
                physical,
                device,
                queue_family,
                queue,
                pool,
                cmd,
                fence,
                staging: vk::Buffer::null(),
                staging_mem: vk::DeviceMemory::null(),
                staging_ptr: std::ptr::null_mut(),
                staging_size: 0,
            })
        }
    }

    fn reserve(&mut self, size: u64) -> bool {
        if self.staging_size >= size {
            return true;
        }
        // SAFETY: our own device and buffer.
        unsafe {
            if self.staging != vk::Buffer::null() {
                self.device.unmap_memory(self.staging_mem);
                self.device.destroy_buffer(self.staging, None);
                self.device.free_memory(self.staging_mem, None);
                self.staging = vk::Buffer::null();
            }
            let Ok(buf) = self.device.create_buffer(
                &vk::BufferCreateInfo::default().size(size).usage(vk::BufferUsageFlags::TRANSFER_SRC | vk::BufferUsageFlags::TRANSFER_DST),
                None,
            ) else {
                return false;
            };
            let req = self.device.get_buffer_memory_requirements(buf);
            let props = self.instance.get_physical_device_memory_properties(self.physical);
            let want = vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
            let Some(index) = (0..props.memory_type_count).find(|&i| {
                req.memory_type_bits & (1 << i) != 0 && props.memory_types[i as usize].property_flags.contains(want)
            }) else {
                return false;
            };
            let Ok(mem) = self.device.allocate_memory(
                &vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(index),
                None,
            ) else {
                return false;
            };
            if self.device.bind_buffer_memory(buf, mem, 0).is_err() {
                return false;
            }
            let Ok(ptr) = self.device.map_memory(mem, 0, size, vk::MemoryMapFlags::empty()) else {
                return false;
            };
            self.staging = buf;
            self.staging_mem = mem;
            self.staging_ptr = ptr.cast();
            self.staging_size = size;
        }
        true
    }

    /// An image of w x h for OpenGL to draw into (its memory as an fd for GL_EXT_memory_object_fd), in GENERAL
    /// layout from now on; None: the device cannot share memory.
    pub fn shared_image(&mut self, width: u32, height: u32, format: vk::Format) -> Option<(Shared, i32)> {
        let mem_fd = self.mem_fd.as_ref()?;
        // SAFETY: objects of our own on our device; the fd goes to OpenGL, which takes it over.
        unsafe {
            let d = &self.device;
            let mut ext = vk::ExternalMemoryImageCreateInfo::default().handle_types(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD);
            let image = d
                .create_image(
                    &vk::ImageCreateInfo::default()
                        .push_next(&mut ext)
                        .image_type(vk::ImageType::TYPE_2D)
                        .format(format)
                        .extent(vk::Extent3D { width, height, depth: 1 })
                        .mip_levels(1)
                        .array_layers(1)
                        .samples(vk::SampleCountFlags::TYPE_1)
                        .tiling(vk::ImageTiling::OPTIMAL)
                        .usage(vk::ImageUsageFlags::TRANSFER_SRC | vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED),
                    None,
                )
                .ok()?;
            let req = d.get_image_memory_requirements(image);
            let props = self.instance.get_physical_device_memory_properties(self.physical);
            let Some(index) = (0..props.memory_type_count).find(|&i| {
                req.memory_type_bits & (1 << i) != 0
                    && props.memory_types[i as usize].property_flags.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
            }) else {
                d.destroy_image(image, None);
                return None;
            };
            let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
            let mut export = vk::ExportMemoryAllocateInfo::default().handle_types(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD);
            let Ok(memory) = d.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .push_next(&mut dedicated)
                    .push_next(&mut export)
                    .allocation_size(req.size)
                    .memory_type_index(index),
                None,
            ) else {
                d.destroy_image(image, None);
                return None;
            };
            if d.bind_image_memory(image, memory, 0).is_err() {
                d.destroy_image(image, None);
                d.free_memory(memory, None);
                return None;
            }
            let Ok(fd) = mem_fd.get_memory_fd(
                &vk::MemoryGetFdInfoKHR::default().memory(memory).handle_type(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD),
            ) else {
                d.destroy_image(image, None);
                d.free_memory(memory, None);
                return None;
            };
            let shared = Shared { image, memory, size: req.size, width, height };
            // GENERAL from now on: OpenGL writes it, we copy from it
            self.one_shot(|d, cmd| {
                let b = vk::ImageMemoryBarrier::default()
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::GENERAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(image)
                    .subresource_range(color_range());
                let all = vk::PipelineStageFlags::ALL_COMMANDS;
                d.cmd_pipeline_barrier(cmd, all, all, vk::DependencyFlags::empty(), &[], &[], &[b]);
            });
            Some((shared, fd))
        }
    }

    /// An image of our own on the GPU (a panel's last picture, zero copy: only what changed is written into it, then it
    /// is copied whole into the swapchain's image), in GENERAL layout from now on.
    pub fn local_image(&mut self, width: u32, height: u32, format: vk::Format) -> Option<Shared> {
        // SAFETY: objects of our own on our device.
        unsafe {
            let d = &self.device;
            let image = d
                .create_image(
                    &vk::ImageCreateInfo::default()
                        .image_type(vk::ImageType::TYPE_2D)
                        .format(format)
                        .extent(vk::Extent3D { width, height, depth: 1 })
                        .mip_levels(1)
                        .array_layers(1)
                        .samples(vk::SampleCountFlags::TYPE_1)
                        .tiling(vk::ImageTiling::OPTIMAL)
                        .usage(vk::ImageUsageFlags::TRANSFER_SRC | vk::ImageUsageFlags::TRANSFER_DST),
                    None,
                )
                .ok()?;
            let req = d.get_image_memory_requirements(image);
            let props = self.instance.get_physical_device_memory_properties(self.physical);
            let Some(index) = (0..props.memory_type_count).find(|&i| {
                req.memory_type_bits & (1 << i) != 0
                    && props.memory_types[i as usize].property_flags.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
            }) else {
                d.destroy_image(image, None);
                return None;
            };
            let Ok(memory) =
                d.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(index), None)
            else {
                d.destroy_image(image, None);
                return None;
            };
            if d.bind_image_memory(image, memory, 0).is_err() {
                d.destroy_image(image, None);
                d.free_memory(memory, None);
                return None;
            }
            self.one_shot(|d, cmd| {
                let b = vk::ImageMemoryBarrier::default()
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::GENERAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(image)
                    .subresource_range(color_range());
                let all = vk::PipelineStageFlags::ALL_COMMANDS;
                d.cmd_pipeline_barrier(cmd, all, all, vk::DependencyFlags::empty(), &[], &[], &[b]);
            });
            Some(Shared { image, memory, size: req.size, width, height })
        }
    }

    /// The box (x, y, w, h) of a local image written (`fill` gets its w x h x 4 bytes, row after row), then the
    /// whole image copied into the swapchain's next image: one submission.
    pub fn local_update(
        &mut self,
        canvas: &Shared,
        swap: &mut Swap,
        (x, y, w, h): (u32, u32, u32, u32),
        fill: impl FnOnce(&mut [u8]),
    ) -> bool {
        let size = u64::from(w) * u64::from(h) * 4;
        if w == 0 || h == 0 || x + w > canvas.width || y + h > canvas.height || !self.reserve(size) {
            return false;
        }
        // SAFETY: the staging buffer holds `size` bytes.
        fill(unsafe { std::slice::from_raw_parts_mut(self.staging_ptr, size as usize) });
        let Ok(index) = swap.sc.acquire_image() else { return false };
        if swap.sc.wait_image(xr::Duration::INFINITE).is_err() {
            return false;
        }
        let dst = swap.images[index as usize];
        let (cw, ch) = (canvas.width.min(swap.width), canvas.height.min(swap.height));
        let staging = self.staging;
        // SAFETY: the swapchain image is ours until released; the canvas stays in GENERAL.
        unsafe {
            self.one_shot(|d, cmd| {
                let all = vk::PipelineStageFlags::ALL_COMMANDS;
                let layers = vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).layer_count(1);
                let region = vk::BufferImageCopy::default()
                    .image_subresource(layers)
                    .image_offset(vk::Offset3D { x: x as i32, y: y as i32, z: 0 })
                    .image_extent(vk::Extent3D { width: w, height: h, depth: 1 });
                d.cmd_copy_buffer_to_image(cmd, staging, canvas.image, vk::ImageLayout::GENERAL, &[region]);
                let mem = vk::MemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .dst_access_mask(vk::AccessFlags::TRANSFER_READ);
                d.cmd_pipeline_barrier(cmd, all, all, vk::DependencyFlags::empty(), &[mem], &[], &[]);
                let barrier = |from, to| {
                    vk::ImageMemoryBarrier::default()
                        .old_layout(from)
                        .new_layout(to)
                        .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
                        .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE)
                        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                        .image(dst)
                        .subresource_range(color_range())
                };
                d.cmd_pipeline_barrier(cmd, all, all, vk::DependencyFlags::empty(), &[], &[],
                    &[barrier(vk::ImageLayout::UNDEFINED, vk::ImageLayout::TRANSFER_DST_OPTIMAL)]);
                let copy = vk::ImageCopy::default()
                    .src_subresource(layers)
                    .dst_subresource(layers)
                    .extent(vk::Extent3D { width: cw, height: ch, depth: 1 });
                d.cmd_copy_image(cmd, canvas.image, vk::ImageLayout::GENERAL, dst, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &[copy]);
                d.cmd_pipeline_barrier(cmd, all, all, vk::DependencyFlags::empty(), &[], &[],
                    &[barrier(vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)]);
            });
        }
        swap.sc.release_image().ok();
        swap.ready = true;
        true
    }

    /// A dmabuf imported: one memory plane (fd, offset, stride) or more with the same fd, its DRM format modifier.
    /// The fd is not taken (a duplicate is given to Vulkan).
    pub fn import_dmabuf(&self, width: u32, height: u32, format: vk::Format, modifier: u64, planes: &[(i32, u32, u32)]) -> Option<Imported> {
        let mem_fd = self.mem_fd.as_ref().filter(|_| self.dmabuf)?;
        let (fd0, _, _) = *planes.first()?;
        // SAFETY: objects of our own; the duplicated fd belongs to Vulkan once the import succeeds.
        unsafe {
            let d = &self.device;
            let layouts: Vec<vk::SubresourceLayout> = planes
                .iter()
                .map(|&(_, offset, stride)| vk::SubresourceLayout {
                    offset: u64::from(offset),
                    size: 0,
                    row_pitch: u64::from(stride),
                    array_pitch: 0,
                    depth_pitch: 0,
                })
                .collect();
            let mut explicit = vk::ImageDrmFormatModifierExplicitCreateInfoEXT::default()
                .drm_format_modifier(modifier)
                .plane_layouts(&layouts);
            let mut ext = vk::ExternalMemoryImageCreateInfo::default().handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
            let image = d
                .create_image(
                    &vk::ImageCreateInfo::default()
                        .push_next(&mut ext)
                        .push_next(&mut explicit)
                        .image_type(vk::ImageType::TYPE_2D)
                        .format(format)
                        .extent(vk::Extent3D { width, height, depth: 1 })
                        .mip_levels(1)
                        .array_layers(1)
                        .samples(vk::SampleCountFlags::TYPE_1)
                        .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
                        .usage(vk::ImageUsageFlags::TRANSFER_SRC),
                    None,
                )
                .ok()?;
            let req = d.get_image_memory_requirements(image);
            let mut fd_props = vk::MemoryFdPropertiesKHR::default();
            if mem_fd.get_memory_fd_properties(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT, fd0, &mut fd_props).is_err() {
                d.destroy_image(image, None);
                return None;
            }
            let bits = req.memory_type_bits & fd_props.memory_type_bits;
            let Some(index) = (0..32).find(|i| bits & (1 << i) != 0) else {
                d.destroy_image(image, None);
                return None;
            };
            let dup = libc::fcntl(fd0, libc::F_DUPFD_CLOEXEC, 0);
            if dup < 0 {
                d.destroy_image(image, None);
                return None;
            }
            let mut import = vk::ImportMemoryFdInfoKHR::default().handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT).fd(dup);
            let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
            let Ok(memory) = d.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .push_next(&mut import)
                    .push_next(&mut dedicated)
                    .allocation_size(req.size)
                    .memory_type_index(index),
                None,
            ) else {
                libc::close(dup);
                d.destroy_image(image, None);
                return None;
            };
            if d.bind_image_memory(image, memory, 0).is_err() {
                d.destroy_image(image, None);
                d.free_memory(memory, None);
                return None;
            }
            Some(Imported { image, memory, width, height, format })
        }
    }

    pub fn free_imported(&self, i: Imported) {
        // SAFETY: our own image and memory, idle (each copy waits for its work).
        unsafe {
            self.device.destroy_image(i.image, None);
            self.device.free_memory(i.memory, None);
        }
    }

    /// An imported dmabuf into the swapchain's next image: taken from the program (the foreign queue family), copied
    /// (the same format) or blitted (the channels in another order; both sRGB, the values kept), given back.
    pub fn copy_imported(&mut self, src: &Imported, swap: &mut Swap, same_format: bool) -> bool {
        let Ok(index) = swap.sc.acquire_image() else { return false };
        if swap.sc.wait_image(xr::Duration::INFINITE).is_err() {
            return false;
        }
        let dst = swap.images[index as usize];
        let (w, h) = (src.width.min(swap.width), src.height.min(swap.height));
        let family = self.queue_family;
        // SAFETY: the swapchain image is ours until released; the dmabuf's image is borrowed and handed back.
        unsafe {
            self.one_shot(|d, cmd| {
                let all = vk::PipelineStageFlags::ALL_COMMANDS;
                let src_barrier = |from_layout, to_layout, from_family, to_family| {
                    vk::ImageMemoryBarrier::default()
                        .old_layout(from_layout)
                        .new_layout(to_layout)
                        .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
                        .dst_access_mask(vk::AccessFlags::MEMORY_READ)
                        .src_queue_family_index(from_family)
                        .dst_queue_family_index(to_family)
                        .image(src.image)
                        .subresource_range(color_range())
                };
                let dst_barrier = |from, to| {
                    vk::ImageMemoryBarrier::default()
                        .old_layout(from)
                        .new_layout(to)
                        .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
                        .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE)
                        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                        .image(dst)
                        .subresource_range(color_range())
                };
                d.cmd_pipeline_barrier(cmd, all, all, vk::DependencyFlags::empty(), &[], &[], &[
                    src_barrier(vk::ImageLayout::GENERAL, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, vk::QUEUE_FAMILY_FOREIGN_EXT, family),
                    dst_barrier(vk::ImageLayout::UNDEFINED, vk::ImageLayout::TRANSFER_DST_OPTIMAL),
                ]);
                let layers = vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).layer_count(1);
                if same_format {
                    let region = vk::ImageCopy::default()
                        .src_subresource(layers)
                        .dst_subresource(layers)
                        .extent(vk::Extent3D { width: w, height: h, depth: 1 });
                    d.cmd_copy_image(cmd, src.image, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, dst, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &[region]);
                } else {
                    let corner = [vk::Offset3D { x: 0, y: 0, z: 0 }, vk::Offset3D { x: w as i32, y: h as i32, z: 1 }];
                    let region = vk::ImageBlit::default().src_subresource(layers).dst_subresource(layers).src_offsets(corner).dst_offsets(corner);
                    d.cmd_blit_image(cmd, src.image, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, dst, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &[region], vk::Filter::NEAREST);
                }
                d.cmd_pipeline_barrier(cmd, all, all, vk::DependencyFlags::empty(), &[], &[], &[
                    src_barrier(vk::ImageLayout::TRANSFER_SRC_OPTIMAL, vk::ImageLayout::GENERAL, family, vk::QUEUE_FAMILY_FOREIGN_EXT),
                    dst_barrier(vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL),
                ]);
            });
        }
        swap.sc.release_image().ok();
        swap.ready = true;
        true
    }

    pub fn free_shared(&self, s: Shared) {
        // SAFETY: our own image and memory, idle (each copy waits for its work).
        unsafe {
            self.device.destroy_image(s.image, None);
            self.device.free_memory(s.memory, None);
        }
    }

    /// Records `f` into the command buffer, submits it and waits.
    unsafe fn one_shot(&self, f: impl FnOnce(&ash::Device, vk::CommandBuffer)) {
        // SAFETY: our own command buffer and fence, used by one call at a time.
        unsafe {
            let d = &self.device;
            d.reset_command_buffer(self.cmd, vk::CommandBufferResetFlags::empty()).ok();
            d.begin_command_buffer(self.cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT)).ok();
            f(d, self.cmd);
            d.end_command_buffer(self.cmd).ok();
            d.reset_fences(&[self.fence]).ok();
            let cmds = [self.cmd];
            d.queue_submit(self.queue, &[vk::SubmitInfo::default().command_buffers(&cmds)], self.fence).ok();
            d.wait_for_fences(&[self.fence], true, u64::MAX).ok();
        }
    }

    /// The shared image into the swapchain's next image: a copy when the formats match, else a blit (it reorders
    /// the channels; both sRGB, the values are kept).
    pub fn copy_shared(&mut self, src: &Shared, swap: &mut Swap, same_format: bool) -> bool {
        let Ok(index) = swap.sc.acquire_image() else { return false };
        if swap.sc.wait_image(xr::Duration::INFINITE).is_err() {
            return false;
        }
        let dst = swap.images[index as usize];
        let (w, h) = (src.width.min(swap.width), src.height.min(swap.height));
        // SAFETY: the swapchain image is ours until released; the shared image stays in GENERAL.
        unsafe {
            self.one_shot(|d, cmd| {
                let barrier = |from, to| {
                    vk::ImageMemoryBarrier::default()
                        .old_layout(from)
                        .new_layout(to)
                        .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
                        .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE)
                        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                        .image(dst)
                        .subresource_range(color_range())
                };
                let all = vk::PipelineStageFlags::ALL_COMMANDS;
                d.cmd_pipeline_barrier(cmd, all, all, vk::DependencyFlags::empty(), &[], &[],
                    &[barrier(vk::ImageLayout::UNDEFINED, vk::ImageLayout::TRANSFER_DST_OPTIMAL)]);
                let layers = vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).layer_count(1);
                if same_format {
                    let region = vk::ImageCopy::default()
                        .src_subresource(layers)
                        .dst_subresource(layers)
                        .extent(vk::Extent3D { width: w, height: h, depth: 1 });
                    d.cmd_copy_image(cmd, src.image, vk::ImageLayout::GENERAL, dst, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &[region]);
                } else {
                    let corner = [vk::Offset3D { x: 0, y: 0, z: 0 }, vk::Offset3D { x: w as i32, y: h as i32, z: 1 }];
                    let region = vk::ImageBlit::default()
                        .src_subresource(layers)
                        .dst_subresource(layers)
                        .src_offsets(corner)
                        .dst_offsets(corner);
                    d.cmd_blit_image(cmd, src.image, vk::ImageLayout::GENERAL, dst, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &[region], vk::Filter::NEAREST);
                }
                d.cmd_pipeline_barrier(cmd, all, all, vk::DependencyFlags::empty(), &[], &[],
                    &[barrier(vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)]);
            });
        }
        swap.sc.release_image().ok();
        swap.ready = true;
        true
    }

    /// The shared image's pixels (w x h x 4, as stored), for a check: through the staging buffer.
    pub fn read_shared(&mut self, src: &Shared) -> Option<Vec<u8>> {
        let size = u64::from(src.width) * u64::from(src.height) * 4;
        if !self.reserve(size) {
            return None;
        }
        // SAFETY: the staging buffer holds `size` bytes; the image stays in GENERAL.
        unsafe {
            let staging = self.staging;
            self.one_shot(|d, cmd| {
                let region = vk::BufferImageCopy::default()
                    .image_subresource(vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).layer_count(1))
                    .image_extent(vk::Extent3D { width: src.width, height: src.height, depth: 1 });
                d.cmd_copy_image_to_buffer(cmd, src.image, vk::ImageLayout::GENERAL, staging, &[region]);
            });
            Some(std::slice::from_raw_parts(self.staging_ptr, size as usize).to_vec())
        }
    }

    pub fn swapchain(session: &xr::Session<xr::Vulkan>, format: u32, width: u32, height: u32) -> Option<Swap> {
        let sc = session
            .create_swapchain(&xr::SwapchainCreateInfo {
                create_flags: xr::SwapchainCreateFlags::EMPTY,
                usage_flags: xr::SwapchainUsageFlags::TRANSFER_DST
                    | xr::SwapchainUsageFlags::TRANSFER_SRC
                    | xr::SwapchainUsageFlags::SAMPLED
                    | xr::SwapchainUsageFlags::COLOR_ATTACHMENT,
                format,
                sample_count: 1,
                width,
                height,
                face_count: 1,
                array_size: 1,
                mip_count: 1,
            })
            .ok()?;
        let images = sc.enumerate_images().ok()?.into_iter().map(vk::Image::from_raw).collect();
        Some(Swap { sc, images, width, height, ready: false })
    }

    /// Pixels (width×height×4, in the swapchain's channel order) into the swapchain's next image.
    pub fn upload(&mut self, swap: &mut Swap, px: &[u8]) -> bool {
        let size = u64::from(swap.width) * u64::from(swap.height) * 4;
        if px.len() as u64 != size || !self.reserve(size) {
            return false;
        }
        let Ok(index) = swap.sc.acquire_image() else { return false };
        if swap.sc.wait_image(xr::Duration::INFINITE).is_err() {
            return false;
        }
        let img = swap.images[index as usize];
        // SAFETY: the staging buffer holds `size` bytes; the image is ours until released.
        unsafe {
            std::ptr::copy_nonoverlapping(px.as_ptr(), self.staging_ptr, px.len());
            let d = &self.device;
            d.reset_command_buffer(self.cmd, vk::CommandBufferResetFlags::empty()).ok();
            d.begin_command_buffer(
                self.cmd,
                &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )
            .ok();
            let range = vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(1);
            let barrier = |from, to| {
                vk::ImageMemoryBarrier::default()
                    .old_layout(from)
                    .new_layout(to)
                    .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
                    .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(img)
                    .subresource_range(range)
            };
            let all = vk::PipelineStageFlags::ALL_COMMANDS;
            d.cmd_pipeline_barrier(self.cmd, all, all, vk::DependencyFlags::empty(), &[], &[],
                &[barrier(vk::ImageLayout::UNDEFINED, vk::ImageLayout::TRANSFER_DST_OPTIMAL)]);
            let region = vk::BufferImageCopy::default()
                .image_subresource(vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).layer_count(1))
                .image_extent(vk::Extent3D { width: swap.width, height: swap.height, depth: 1 });
            d.cmd_copy_buffer_to_image(self.cmd, self.staging, img, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &[region]);
            d.cmd_pipeline_barrier(self.cmd, all, all, vk::DependencyFlags::empty(), &[], &[],
                &[barrier(vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)]);
            d.end_command_buffer(self.cmd).ok();
            d.reset_fences(&[self.fence]).ok();
            let cmds = [self.cmd];
            d.queue_submit(self.queue, &[vk::SubmitInfo::default().command_buffers(&cmds)], self.fence).ok();
            d.wait_for_fences(&[self.fence], true, u64::MAX).ok();
        }
        swap.sc.release_image().ok();
        swap.ready = true;
        true
    }
}

fn color_range() -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(1)
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: our own objects, the device idle first. The instance and device stay (the session's).
        unsafe {
            self.device.device_wait_idle().ok();
            if self.staging != vk::Buffer::null() {
                self.device.unmap_memory(self.staging_mem);
                self.device.destroy_buffer(self.staging, None);
                self.device.free_memory(self.staging_mem, None);
            }
            self.device.destroy_fence(self.fence, None);
            self.device.destroy_command_pool(self.pool, None);
        }
    }
}
