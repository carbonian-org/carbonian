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
            #[allow(clippy::missing_transmute_annotations)]
            let raw_dev = xr_instance
                .create_vulkan_device(
                    system,
                    std::mem::transmute(entry.static_fn().get_instance_proc_addr),
                    physical.as_raw() as _,
                    std::ptr::from_ref(&vk::DeviceCreateInfo::default().queue_create_infos(&queues)).cast(),
                )
                .map_err(|e| format!("XR Vulkan device: {e}"))?
                .map_err(|e| format!("Vulkan device: {}", vk::Result::from_raw(e)))?;
            let device = ash::Device::load(instance.fp_v1_0(), vk::Device::from_raw(raw_dev as _));
            let queue = device.get_device_queue(queue_family, 0);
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
                &vk::BufferCreateInfo::default().size(size).usage(vk::BufferUsageFlags::TRANSFER_SRC),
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

    pub fn swapchain(session: &xr::Session<xr::Vulkan>, format: u32, width: u32, height: u32) -> Option<Swap> {
        let sc = session
            .create_swapchain(&xr::SwapchainCreateInfo {
                create_flags: xr::SwapchainCreateFlags::EMPTY,
                usage_flags: xr::SwapchainUsageFlags::TRANSFER_DST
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
