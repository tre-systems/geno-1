#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct VoiceVisualPacked {
    // xyz = world position, w = pulse (0..1.5)
    pub(crate) world_pulse: [f32; 4],
    // x = muted (0 or 1), y = hovered (0..1), z = dist_norm (0..1), w = pitch_norm (0..1)
    pub(crate) flags: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct ControlOrbPacked {
    // xy = center UV (0..1), z = hover (0..1), w = click pulse (0..1)
    pub(crate) uv_state: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct ControlsUniforms {
    pub(crate) resolution: [f32; 2],
    pub(crate) time: f32,
    pub(crate) dock_alpha: f32,
    pub(crate) playing: f32,
    pub(crate) tempo_norm: f32,
    pub(crate) beat_phase: f32,
    pub(crate) orb_radius_uv_y: f32,
    pub(crate) harmony: [f32; 4],
    pub(crate) listener_uv: [f32; 2],
    pub(crate) camera_z: f32,
    pub(crate) rail_half_x: f32,
    pub(crate) voices: [VoiceVisualPacked; 3],
    pub(crate) controls: [ControlOrbPacked; 4],
}

/// Snapshot passed to [`crate::render::GpuState::render`] for the spatial mixing
/// geometry and interactive 3D control orbs.
#[derive(Clone, Copy, Debug)]
pub struct ControlsFrame {
    pub dock_alpha: f32,
    pub playing: bool,
    pub tempo_norm: f32,
    pub beat_phase: f32,
    pub scale_norm: f32,
    pub drag_active: bool,
    pub voice_muted: [bool; 3],
    pub voice_hover: [f32; 3],
    pub voice_dist_norm: [f32; 3],
    pub control_uv: [[f32; 2]; 4],
    pub control_hover: [f32; 4],
    pub control_pulse: [f32; 4],
    pub orb_radius_uv_y: f32,
}

impl Default for ControlsFrame {
    fn default() -> Self {
        Self {
            dock_alpha: 1.0,
            playing: false,
            tempo_norm: 0.23,
            beat_phase: 0.0,
            scale_norm: 0.0,
            drag_active: false,
            voice_muted: [false; 3],
            voice_hover: [0.0; 3],
            voice_dist_norm: [0.4, 0.4, 0.4],
            control_uv: [[0.5, 0.88]; 4],
            control_hover: [0.0; 4],
            control_pulse: [0.0; 4],
            orb_radius_uv_y: 0.036,
        }
    }
}

pub(crate) struct ControlsResources {
    pub(crate) pipeline: wgpu::RenderPipeline,
    pub(crate) uniform_buffer: wgpu::Buffer,
    pub(crate) bind_group: wgpu::BindGroup,
}

pub(crate) fn create_controls_resources(
    device: &wgpu::Device,
    hdr_format: wgpu::TextureFormat,
) -> ControlsResources {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("controls_shader"),
        source: wgpu::ShaderSource::Wgsl(crate::core::CONTROLS_WGSL.into()),
    });
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("controls_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("controls_pl"),
        bind_group_layouts: &[Some(&bgl)],
        immediate_size: 0,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("controls_pipeline"),
        layout: Some(&pl),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_fullscreen"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_controls"),
            targets: &[Some(wgpu::ColorTargetState {
                format: hdr_format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        cache: None,
        multiview_mask: None,
    });
    let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("controls_uniforms"),
        size: std::mem::size_of::<ControlsUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("controls_bg"),
        layout: &bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: uniform_buffer.as_entire_binding(),
        }],
    });

    ControlsResources {
        pipeline,
        uniform_buffer,
        bind_group,
    }
}
