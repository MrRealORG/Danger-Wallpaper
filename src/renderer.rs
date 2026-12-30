//! Direct3D 11 renderer: one pipeline, one draw call per frame, nothing allocated per frame.

use crate::config::Settings;
use crate::mesh::{MeshData, Vertex};
use crate::scene::FrameUniforms;
use crate::textures::{self, Material};
use crate::{clock, lock_screen};
use std::path::PathBuf;
use windows::core::{s, Interface, PCSTR};
use windows::Win32::Foundation::{HMODULE, HWND, RECT};
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCompile, D3DCOMPILE_ENABLE_STRICTNESS, D3DCOMPILE_OPTIMIZATION_LEVEL3};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

const SHADER_SRC: &str = include_str!("../shaders/wallpaper.hlsl");

/// Constant buffer b1 (written on start / resize only).
#[repr(C)]
#[derive(Clone, Copy)]
struct CameraCb {
    view_proj: [f32; 16],
    eye_pos: [f32; 4],
    bg_top: [f32; 4],
    bg_bottom: [f32; 4],
    rim_color: [f32; 4],
    screen: [f32; 4],
    scene: [f32; 4],
    moon: [f32; 4],
    sun_dir: [f32; 4],
    sky_state: [f32; 4],
    moon_base: [f32; 4],
    clock: [f32; 4],
    clock_time: [f32; 4],
    fx: [f32; 4],
    body: [f32; 4],
    atmo: [f32; 4],
}
const _: () = assert!(core::mem::size_of::<CameraCb>() == 304);

/// Live, user-driven parts of a vista scene (moon and clock positions, clock digits, sky FX).
/// Written to the camera buffer only when something changes.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Vista {
    pub moon: [f32; 3],
    /// xyz centre, w = digit height (world units).
    pub clock: [f32; 4],
    /// hours, minutes, seconds, 1 = show seconds.
    pub clock_time: [f32; 4],
    /// shooting stars, clouds, aurora, clock visible (1/0).
    pub fx: [f32; 4],
}

/// Vista projection (camera at the origin looking +Z): x/y scales and the horizon offset.
/// Vertical FOV ~40 deg; the width follows the aspect, so 4:3 through 32:9 fill edge to edge.
/// Portrait / near-square screens get a wider vertical FOV so the moon and peaks stay in frame.
pub fn vista_proj(aspect: f32) -> (f32, f32, f32) {
    let ys = 2.75f32 * (aspect / 1.25).clamp(0.62, 1.0);
    (ys / aspect, ys, -0.32)
}

/// What picking needs to turn the cursor into a direction in the scene.
#[derive(Clone, Copy, Debug)]
pub struct Projection {
    pub xs: f32,
    pub ys: f32,
    pub oy: f32,
    pub surface: RECT,
}

/// Where the primary monitor sits inside the virtual screen (pixels), so the object is framed on it.
#[derive(Clone, Copy, Debug)]
pub struct Framing {
    pub surface: RECT,
    pub primary: RECT,
}

/// Everything about how the object looks, taken from the settings file.
#[derive(Clone, Debug)]
pub struct Look {
    pub scene: crate::scene::Mode,
    pub material: Material,
    pub matcap: Option<PathBuf>,
    pub normal_map: Option<PathBuf>,
    pub normal_strength: Option<f32>,
    pub rim_color: Option<[f32; 3]>,
    pub bg_top: Option<[f32; 3]>,
    pub bg_bottom: Option<[f32; 3]>,
    pub object_size: f32,
    pub sky: crate::sky::SkyState,
    /// Planets & Moon scene: which body, and its size on the primary monitor.
    pub body: crate::space::Body,
    pub body_size: f32,
    /// Direction toward the sun for the moon (phase) and planets.
    pub sun_dir: [f32; 3],
    /// Base-colour texture of the user's .glb (object scene).
    pub model_texture: Option<std::sync::Arc<crate::mesh::GlbTexture>>,
}

impl Look {
    pub fn from_settings(s: &Settings) -> Self {
        Self {
            scene: s.scene,
            material: s.material,
            matcap: s.matcap.clone(),
            normal_map: s.normal_map.clone(),
            normal_strength: s.normal_strength,
            rim_color: s.rim_color,
            bg_top: s.bg_top,
            bg_bottom: s.bg_bottom,
            object_size: s.object_size,
            sky: crate::sky::state(s.sky),
            body: s.body,
            body_size: s.body_size,
            sun_dir: match (s.scene, s.moon_phase) {
                (crate::scene::Mode::Space, _) if s.body != crate::space::Body::Moon => crate::space::PLANET_SUN,
                (_, Some(angle)) => crate::space::sun_dir_for_phase(angle),
                (_, None) => crate::space::sun_dir_for_phase(crate::space::moon_phase_angle()),
            },
            model_texture: None,
        }
    }
}

pub struct Renderer {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    swap: IDXGISwapChain1,
    back: Option<ID3D11Texture2D>,
    msaa_target: Option<ID3D11Texture2D>,
    rtv: Option<ID3D11RenderTargetView>,
    dsv: Option<ID3D11DepthStencilView>,
    vb: Option<ID3D11Buffer>,
    ib: Option<ID3D11Buffer>,
    cb_frame: ID3D11Buffer,
    cb_display: ID3D11Buffer,
    last_display: Option<[f32; 12]>,
    clock_tex: ID3D11Texture2D,
    clock_view: ID3D11ShaderResourceView,
    face: clock::Face,
    stamp: Option<clock::Stamp>,
    pub preview: Option<lock_screen::Preview>,
    cb_camera: ID3D11Buffer,
    // Kept alive for the pipeline's lifetime (bound once).
    _vs: ID3D11VertexShader,
    _ps: ID3D11PixelShader,
    _layout: ID3D11InputLayout,
    matcap: ID3D11ShaderResourceView,
    normal: ID3D11ShaderResourceView,
    /// t2: surface colour (+A extra channel), t3: second map (night lights / rings).
    albedo: ID3D11ShaderResourceView,
    aux: ID3D11ShaderResourceView,
    albedo_key: String,
    _samplers: [Option<ID3D11SamplerState>; 2],
    _raster: ID3D11RasterizerState,
    _depth: ID3D11DepthStencilState,
    _blend: ID3D11BlendState,
    index_count: u32,
    width: u32,
    height: u32,
    flip_model: bool,
    msaa: u32,
    msaa_request: u32,
    look: Look,
    stage: f32,
    framing: Framing,
    vista: Vista,
}

fn compile(entry: PCSTR, target: PCSTR) -> windows::core::Result<ID3DBlob> {
    let source = SHADER_SRC;
    #[cfg(test)]
    let raw = std::env::var_os("DEV_SHADER").and_then(|p| std::fs::read_to_string(p).ok());
    #[cfg(test)]
    let source = raw.as_deref().unwrap_or(source);
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    let hr = unsafe {
        D3DCompile(
            source.as_ptr() as *const _,
            source.len(),
            s!("wallpaper.hlsl"),
            None,
            None,
            entry,
            target,
            D3DCOMPILE_ENABLE_STRICTNESS | D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    if let Err(e) = hr {
        if let Some(err) = errors {
            let msg = unsafe { std::slice::from_raw_parts(err.GetBufferPointer() as *const u8, err.GetBufferSize()) };
            #[cfg(test)] eprintln!("{}", String::from_utf8_lossy(msg));
            crate::log(&format!("shader compile error: {}", String::from_utf8_lossy(msg)));
        }
        return Err(e);
    }
    code.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))
}

fn blob_bytes(b: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()) }
}

fn create_device() -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let levels = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
    let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED;
    for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let mut device = None;
        let mut ctx = None;
        let r = unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                flags,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut ctx),
            )
        };
        if r.is_ok() {
            if let (Some(d), Some(c)) = (device, ctx) {
                return Ok((d, c));
            }
        }
    }
    Err(windows::Win32::Foundation::E_FAIL.into())
}

fn create_swapchain(device: &ID3D11Device, hwnd: HWND, w: u32, h: u32) -> windows::core::Result<(IDXGISwapChain1, bool)> {
    unsafe {
        let dxgi_device: IDXGIDevice1 = device.cast()?;
        // One queued frame: lowest latency and the smallest memory footprint.
        let _ = dxgi_device.SetMaximumFrameLatency(1);
        let adapter = dxgi_device.GetAdapter()?;
        let factory: IDXGIFactory2 = adapter.GetParent()?;

        let mut desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: w,
            Height: h,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            Flags: 0,
        };
        let swap = match factory.CreateSwapChainForHwnd(device, hwnd, &desc, None, None) {
            Ok(s) => (s, true),
            Err(_) => {
                // Older drivers / unusual parents: fall back to the blt model.
                desc.SwapEffect = DXGI_SWAP_EFFECT_DISCARD;
                desc.BufferCount = 1;
                (factory.CreateSwapChainForHwnd(device, hwnd, &desc, None, None)?, false)
            }
        };
        let _ = factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER | DXGI_MWA_NO_WINDOW_CHANGES);
        Ok(swap)
    }
}

impl Renderer {
    pub fn new(hwnd: HWND, framing: Framing, look: &Look, msaa_request: u32, mesh: &MeshData) -> windows::core::Result<Self> {
        let (device, ctx) = create_device()?;
        let msaa = if look.scene.backdrop() { 1 } else { pick_msaa(&device, msaa_request) };
        let w = (framing.surface.right - framing.surface.left).max(1) as u32;
        let h = (framing.surface.bottom - framing.surface.top).max(1) as u32;
        let (swap, flip_model) = create_swapchain(&device, hwnd, w, h)?;

        unsafe {
            // ---- shaders + input layout
            let vs_blob = compile(s!("vs_main"), s!("vs_4_0"))?;
            let ps_blob = compile(s!("ps_main"), s!("ps_4_0"))?;
            let mut vs = None;
            device.CreateVertexShader(blob_bytes(&vs_blob), None, Some(&mut vs))?;
            let mut ps = None;
            device.CreatePixelShader(blob_bytes(&ps_blob), None, Some(&mut ps))?;
            let vs = vs.ok_or(windows::Win32::Foundation::E_FAIL)?;
            let ps = ps.ok_or(windows::Win32::Foundation::E_FAIL)?;

            let elements = [
                D3D11_INPUT_ELEMENT_DESC {
                    SemanticName: s!("POSITION"),
                    SemanticIndex: 0,
                    Format: DXGI_FORMAT_R32G32B32_FLOAT,
                    InputSlot: 0,
                    AlignedByteOffset: 0,
                    InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                    InstanceDataStepRate: 0,
                },
                D3D11_INPUT_ELEMENT_DESC {
                    SemanticName: s!("NORMAL"),
                    SemanticIndex: 0,
                    Format: DXGI_FORMAT_R32G32B32_FLOAT,
                    InputSlot: 0,
                    AlignedByteOffset: 12,
                    InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                    InstanceDataStepRate: 0,
                },
                D3D11_INPUT_ELEMENT_DESC {
                    SemanticName: s!("TEXCOORD"),
                    SemanticIndex: 0,
                    Format: DXGI_FORMAT_R32G32_FLOAT,
                    InputSlot: 0,
                    AlignedByteOffset: 24,
                    InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                    InstanceDataStepRate: 0,
                },
            ];
            let mut layout = None;
            device.CreateInputLayout(&elements, blob_bytes(&vs_blob), Some(&mut layout))?;
            let layout = layout.ok_or(windows::Win32::Foundation::E_FAIL)?;

            // ---- constant buffers
            let cb_frame = Self::dynamic_cb(&device, core::mem::size_of::<FrameUniforms>() as u32)?;
            let cb_camera = Self::dynamic_cb(&device, core::mem::size_of::<CameraCb>() as u32)?;

            // ---- textures (CPU copies dropped right after upload)
            let (matcap, normal) = make_textures(&device, &ctx, look)?;
            let (albedo, aux) = make_albedo(&device, &ctx, look)?;

            // ---- fixed-function state
            let mut clamp = None;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    MaxLOD: f32::MAX,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    ..Default::default()
                },
                Some(&mut clamp),
            )?;
            let mut wrap = None;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_WRAP,
                    AddressV: D3D11_TEXTURE_ADDRESS_WRAP,
                    AddressW: D3D11_TEXTURE_ADDRESS_WRAP,
                    MaxLOD: f32::MAX,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    ..Default::default()
                },
                Some(&mut wrap),
            )?;

            let mut raster = None;
            device.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    DepthClipEnable: true.into(),
                    MultisampleEnable: true.into(),
                    ..Default::default()
                },
                Some(&mut raster),
            )?;
            let raster = raster.ok_or(windows::Win32::Foundation::E_FAIL)?;

            let mut depth = None;
            device.CreateDepthStencilState(
                &D3D11_DEPTH_STENCIL_DESC {
                    DepthEnable: true.into(),
                    DepthWriteMask: D3D11_DEPTH_WRITE_MASK_ALL,
                    DepthFunc: D3D11_COMPARISON_LESS_EQUAL,
                    ..Default::default()
                },
                Some(&mut depth),
            )?;
            let depth = depth.ok_or(windows::Win32::Foundation::E_FAIL)?;

            // Alpha-to-coverage: the clock's anti-aliased edges and glow, with no blending pass.
            let mut bd = D3D11_BLEND_DESC { AlphaToCoverageEnable: true.into(), ..Default::default() };
            bd.RenderTarget[0].RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
            let mut blend = None;
            device.CreateBlendState(&bd, Some(&mut blend))?;
            let blend = blend.ok_or(windows::Win32::Foundation::E_FAIL)?;

            let cb_display = Self::dynamic_cb(&device, 48)?;
            let mut clock_tex = None;
            device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: clock::WIDTH as u32,
                    Height: clock::HEIGHT as u32,
                    MipLevels: 4,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_R8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                    MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut clock_tex),
            )?;
            let clock_tex = clock_tex.ok_or(windows::Win32::Foundation::E_FAIL)?;
            let mut view = None;
            device.CreateShaderResourceView(&clock_tex, None, Some(&mut view))?;
            ctx.PSSetShaderResources(4, Some(core::slice::from_ref(&view)));
            let clock_view = view.ok_or(windows::Win32::Foundation::E_FAIL)?;
            let mut r = Self {
                cb_display,
                last_display: None,
                clock_tex,
                clock_view,
                face: clock::Face::new(),
                stamp: None,
                preview: None,
                device,
                ctx,
                swap,
                back: None,
                msaa_target: None,
                rtv: None,
                dsv: None,
                vb: None,
                ib: None,
                cb_frame,
                cb_camera,
                _vs: vs,
                _ps: ps,
                _layout: layout,
                matcap,
                normal,
                albedo,
                aux,
                albedo_key: albedo_key(look),
                _samplers: [clamp, wrap],
                _raster: raster,
                _depth: depth,
                _blend: blend,
                index_count: 0,
                width: w,
                height: h,
                flip_model,
                msaa,
                msaa_request,
                look: look.clone(),
                stage: 0.0,
                framing,
                vista: Vista::default(),
            };
            r.create_targets(look.scene)?;
            r.upload_mesh(mesh)?;
            r.bind_pipeline();
            r.write_camera()?;
            Ok(r)
        }
    }

    pub fn is_flip_model(&self) -> bool {
        self.flip_model
    }

    pub fn msaa(&self) -> u32 {
        self.msaa
    }

    /// Moon / clock positions, clock digits, sky FX. One small buffer write, only on change.
    pub fn set_vista(&mut self, v: &Vista) -> windows::core::Result<()> {
        if self.vista == *v {
            return Ok(());
        }
        self.vista = *v;
        self.write_camera()
    }

    /// Projection for picking (vista scenes only).
    pub fn projection(&self) -> Projection {
        let surf = self.framing.surface;
        let sw = (surf.right - surf.left).max(1) as f32;
        let sh = (surf.bottom - surf.top).max(1) as f32;
        let (xs, ys, oy) = vista_proj(sw / sh);
        Projection { xs, ys, oy, surface: surf }
    }

    /// New time-of-day palette (once a minute at most): only the camera constants change.
    pub fn set_sky(&mut self, sky: crate::sky::SkyState) -> windows::core::Result<()> {
        if self.look.sky == sky {
            return Ok(());
        }
        self.look.sky = sky;
        self.write_camera()
    }

    /// Swap material / textures / colours / size without touching the device or swap chain.
    pub fn set_look(&mut self, look: &Look) -> windows::core::Result<()> {
        // Clock-only changes must not regenerate the procedural textures.
        if (look.scene.backdrop()) != (self.look.scene.backdrop())
            || look.material != self.look.material
            || look.matcap != self.look.matcap
            || look.normal_map != self.look.normal_map
            || look.matcap.is_some()
            || look.normal_map.is_some()
        {
            let (matcap, normal) = make_textures(&self.device, &self.ctx, look)?;
            self.matcap = matcap;
            self.normal = normal;
        }
        if look.scene != self.look.scene {
            let count = if look.scene.backdrop() { 1 } else { pick_msaa(&self.device, self.msaa_request) };
            if count != self.msaa || (look.scene.backdrop()) != self.dsv.is_none() {
                self.msaa = count;
                self.create_targets(look.scene)?;
            }
        }
        // Planet maps are big: decode only when the body / source actually changes.
        let key = albedo_key(look);
        if key != self.albedo_key {
            let (albedo, aux) = make_albedo(&self.device, &self.ctx, look)?;
            self.albedo = albedo;
            self.aux = aux;
            self.albedo_key = key;
        }
        self.look = look.clone();
        self.bind_textures();
        self.write_camera()
    }

    fn dynamic_cb(device: &ID3D11Device, size: u32) -> windows::core::Result<ID3D11Buffer> {
        let mut b = None;
        unsafe {
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size,
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut b),
            )?;
        }
        b.ok_or_else(|| windows::Win32::Foundation::E_FAIL.into())
    }

    fn texture(device: &ID3D11Device, size: u32, mips: &[Vec<u8>]) -> windows::core::Result<ID3D11ShaderResourceView> {
        let init: Vec<D3D11_SUBRESOURCE_DATA> = mips
            .iter()
            .enumerate()
            .map(|(i, m)| D3D11_SUBRESOURCE_DATA {
                pSysMem: m.as_ptr() as *const _,
                SysMemPitch: (size >> i).max(1) * 4,
                SysMemSlicePitch: 0,
            })
            .collect();
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size,
            Height: size,
            MipLevels: mips.len() as u32,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        unsafe {
            let mut tex = None;
            device.CreateTexture2D(&desc, Some(init.as_ptr()), Some(&mut tex))?;
            let tex = tex.ok_or(windows::Win32::Foundation::E_FAIL)?;
            let mut srv = None;
            device.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
            srv.ok_or_else(|| windows::Win32::Foundation::E_FAIL.into())
        }
    }

    fn texture_rect(device: &ID3D11Device, w: u32, h: u32, mips: &[Vec<u8>]) -> windows::core::Result<ID3D11ShaderResourceView> {
        let init = D3D11_SUBRESOURCE_DATA { pSysMem: mips[0].as_ptr() as *const _, SysMemPitch: w * 4, SysMemSlicePitch: 0 };
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        unsafe {
            let mut tex = None;
            device.CreateTexture2D(&desc, Some(&init), Some(&mut tex))?;
            let tex = tex.ok_or(windows::Win32::Foundation::E_FAIL)?;
            let mut srv = None;
            device.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
            srv.ok_or_else(|| windows::Win32::Foundation::E_FAIL.into())
        }
    }

    /// Full mip chain built by the GPU (used for user normal maps of any size).
    fn texture_with_gpu_mips(
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        w: u32,
        h: u32,
        rgba: &[u8],
    ) -> windows::core::Result<ID3D11ShaderResourceView> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 0, // full chain
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        };
        unsafe {
            let mut tex = None;
            device.CreateTexture2D(&desc, None, Some(&mut tex))?;
            let tex = tex.ok_or(windows::Win32::Foundation::E_FAIL)?;
            ctx.UpdateSubresource(&tex, 0, None, rgba.as_ptr() as *const _, w * 4, 0);
            let mut srv = None;
            device.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
            let srv = srv.ok_or(windows::Win32::Foundation::E_FAIL)?;
            ctx.GenerateMips(&srv);
            Ok(srv)
        }
    }

    fn create_targets(&mut self, scene: crate::scene::Mode) -> windows::core::Result<()> {
        unsafe {
            let back: ID3D11Texture2D = self.swap.GetBuffer(0)?;
            let samples = DXGI_SAMPLE_DESC { Count: self.msaa, Quality: 0 };
            let mut rtv = None;
            if self.msaa > 1 {
                // Render into a multisampled target, resolve into the back buffer once per frame.
                let mut tex = None;
                self.device.CreateTexture2D(
                    &D3D11_TEXTURE2D_DESC {
                        Width: self.width,
                        Height: self.height,
                        MipLevels: 1,
                        ArraySize: 1,
                        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        SampleDesc: samples,
                        Usage: D3D11_USAGE_DEFAULT,
                        BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                        CPUAccessFlags: 0,
                        MiscFlags: 0,
                    },
                    None,
                    Some(&mut tex),
                )?;
                let tex = tex.ok_or(windows::Win32::Foundation::E_FAIL)?;
                self.device.CreateRenderTargetView(&tex, None, Some(&mut rtv))?;
                self.msaa_target = Some(tex);
            } else {
                self.device.CreateRenderTargetView(&back, None, Some(&mut rtv))?;
                self.msaa_target = None;
            }
            self.rtv = rtv;
            self.back = Some(back);

            // A single photo triangle has no depth competition.
            if scene.backdrop() {
                self.dsv = None;
            } else {
                let mut depth_tex = None;
                self.device.CreateTexture2D(
                    &D3D11_TEXTURE2D_DESC {
                        Width: self.width,
                        Height: self.height,
                        MipLevels: 1,
                        ArraySize: 1,
                        Format: DXGI_FORMAT_D24_UNORM_S8_UINT,
                        SampleDesc: samples,
                        Usage: D3D11_USAGE_DEFAULT,
                        BindFlags: D3D11_BIND_DEPTH_STENCIL.0 as u32,
                        CPUAccessFlags: 0,
                        MiscFlags: 0,
                    },
                    None,
                    Some(&mut depth_tex),
                )?;
                let depth_tex = depth_tex.ok_or(windows::Win32::Foundation::E_FAIL)?;
                let mut dsv = None;
                self.device.CreateDepthStencilView(&depth_tex, None, Some(&mut dsv))?;
                self.dsv = dsv;
            }

            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: self.width as f32,
                Height: self.height as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            self.ctx.RSSetViewports(Some(&[vp]));
        }
        Ok(())
    }

    fn bind_pipeline(&self) {
        unsafe {
            let c = &self.ctx;
            c.IASetInputLayout(&self._layout);
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self._vs, None);
            c.PSSetShader(&self._ps, None);
            let cbs = [Some(self.cb_frame.clone()), Some(self.cb_camera.clone()), Some(self.cb_display.clone())];
            c.VSSetConstantBuffers(0, Some(&cbs));
            c.PSSetConstantBuffers(0, Some(&cbs));
            c.PSSetSamplers(0, Some(&self._samplers));
            c.RSSetState(&self._raster);
            c.OMSetDepthStencilState(&self._depth, 0);
            c.OMSetBlendState(&self._blend, None, 0xffff_ffff);
            self.bind_geometry();
        }
        self.bind_textures();
    }

    fn bind_textures(&self) {
        unsafe {
            self.ctx.PSSetShaderResources(
                0,
                Some(&[Some(self.matcap.clone()), Some(self.normal.clone()), Some(self.albedo.clone()), Some(self.aux.clone())]),
            );
        }
    }

    fn bind_geometry(&self) {
        unsafe {
            let stride = core::mem::size_of::<Vertex>() as u32;
            let offset = 0u32;
            self.ctx.IASetVertexBuffers(0, 1, Some(&self.vb), Some(&stride), Some(&offset));
            self.ctx.IASetIndexBuffer(self.ib.as_ref(), DXGI_FORMAT_R32_UINT, 0);
        }
    }

    /// Replace the static vertex / index buffers (startup and "Reload Model").
    pub fn upload_mesh(&mut self, mesh: &MeshData) -> windows::core::Result<()> {
        unsafe {
            let mut vb = None;
            self.device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: (mesh.vertices.len() * core::mem::size_of::<Vertex>()) as u32,
                    Usage: D3D11_USAGE_IMMUTABLE,
                    BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32,
                    ..Default::default()
                },
                Some(&D3D11_SUBRESOURCE_DATA { pSysMem: mesh.vertices.as_ptr() as *const _, ..Default::default() }),
                Some(&mut vb),
            )?;
            let mut ib = None;
            self.device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: (mesh.indices.len() * 4) as u32,
                    Usage: D3D11_USAGE_IMMUTABLE,
                    BindFlags: D3D11_BIND_INDEX_BUFFER.0 as u32,
                    ..Default::default()
                },
                Some(&D3D11_SUBRESOURCE_DATA { pSysMem: mesh.indices.as_ptr() as *const _, ..Default::default() }),
                Some(&mut ib),
            )?;
            self.vb = vb;
            self.ib = ib;
            self.index_count = mesh.total_index_count();
            self.stage = match mesh.vertices.first() {
                Some(v) if v.uv[1] == -4500. && v.uv[0] >= 13. => -2.,
                Some(v) if v.uv[1] == -4500. => -1.,
                _ => 0.,
            };
        }
        self.bind_geometry();
        Ok(())
    }

    fn write_camera(&self) -> windows::core::Result<()> {
        let surf = self.framing.surface;
        let prim = self.framing.primary;
        let sw = (surf.right - surf.left).max(1) as f32;
        let sh = (surf.bottom - surf.top).max(1) as f32;
        let ph = (prim.bottom - prim.top).max(1) as f32;
        let aspect = sw / sh;

        let cam = match self.look.scene {
            crate::scene::Mode::Object | crate::scene::Mode::Sculpture(_) | crate::scene::Mode::Still | crate::scene::Mode::Moonveil | crate::scene::Mode::Opal | crate::scene::Mode::Space => {
                let space = self.look.scene == crate::scene::Mode::Space;
                // Object (unit sphere, diameter 2) fills `object_size` of the primary monitor's height;
                // a planet fills `body_size` (above 1 it overflows the screen for a true close-up).
                let dist = 7.5f32;
                let size = if space { self.look.body_size.clamp(0.25, 2.5) } else { self.look.object_size.clamp(0.2, 0.9) };
                // Saturn's rings count toward the size, so the whole system fits.
                let extent = if space { self.look.body.info().ring.map(|r| r.1 * 1.02).unwrap_or(1.0) } else { 1.0 };
                let half_h_primary = extent / size;
                let half_h = half_h_primary * sh / ph;
                let ys = dist / half_h;
                let xs = ys / aspect;
                let (zn, zf) = (dist - 3.0 * extent, dist + 3.0 * extent);
                let q = zf / (zf - zn);

                // Off-centre projection: centre the object on the primary monitor.
                let pcx = (prim.left + prim.right) as f32 * 0.5 - surf.left as f32;
                let sculpture = matches!(self.look.scene, crate::scene::Mode::Sculpture(_));
                let pcy = (prim.top + prim.bottom) as f32 * 0.5 - surf.top as f32
                    + if sculpture { ph * (0.49 - size * 0.5).clamp(0., 0.12) } else { 0. };
                let ox = (pcx / sw) * 2.0 - 1.0;
                let oy = 1.0 - (pcy / sh) * 2.0;

                // Row-vector LH: view = translate(0,0,dist); view_proj = V * P.
                let view_proj = [xs, 0.0, 0.0, 0.0, 0.0, ys, 0.0, 0.0, ox, oy, q, 1.0, ox * dist, oy * dist, q * dist - zn * q, dist];
                let (rim, nstr, top, bottom) = self.look.material.palette();
                let info = self.look.body.info();
                let ring = info.ring.unwrap_or((0.0, 0.0));
                let (rim, top, bottom) = if space {
                    // Deep space: near-black sky, the halo takes the atmosphere's colour.
                    let glow = [info.atmo[0] * info.atmo_strength, info.atmo[1] * info.atmo_strength, info.atmo[2] * info.atmo_strength];
                    (if info.atmo_strength > 0.0 { glow } else { [0.55, 0.55, 0.6] }, [0.0, 0.0, 0.004], [0.006, 0.008, 0.016])
                } else {
                    if let crate::scene::Mode::Sculpture(shape) = self.look.scene {
                        use crate::scene::Shape::*;
                        let tint = match shape {
                            Orbit => [0.38, 0.73, 1.],
                            Bloom => [1., 0.35, 0.49],
                            Gyre => [0.37, 0.98, 0.81],
                            Pearls => [0.67, 0.51, 1.],
                            Ripple => [1., 0.55, 0.23],
                            Twist => [0.41, 0.44, 1.],
                        };
                        (tint, [0.019, 0.022, 0.061], tint.map(|v| v * 0.31))
                    } else {
                        (rim, top, bottom)
                    }
                };
                let sd = self.look.sun_dir;
                CameraCb {
                    view_proj,
                    eye_pos: [0.0, 0.0, -dist, 0.0],
                    bg_top: rgba(self.look.bg_top.unwrap_or(top)),
                    bg_bottom: rgba(self.look.bg_bottom.unwrap_or(bottom)),
                    rim_color: with_a(self.look.rim_color.unwrap_or(rim), self.look.normal_strength.unwrap_or(nstr)),
                    screen: [sw, sh, 1.0 / sw, 1.0 / sh],
                    scene: [if space { 3.0 } else { self.stage }, 1.0e9, 0.0, 0.0],
                    moon: [0.0, 0.0, 0.0, 1.0],
                    sun_dir: [sd[0], sd[1], sd[2], 0.0],
                    sky_state: [if space { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
                    moon_base: [0.0; 4],
                    clock: [0.0; 4],
                    clock_time: [0.0; 4],
                    fx: [self.vista.fx[0], 0.0, 0.0, 0.0],
                    body: if space {
                        [self.look.body.id(), info.bump, ring.0, ring.1]
                    } else {
                        [if self.look.model_texture.is_some() { 1.0 } else { -1.0 }, if sculpture { 1.0 } else { 0.0 }, 0.0, 0.0]
                    },
                    atmo: [info.atmo[0], info.atmo[1], info.atmo[2], if space { info.atmo_strength } else { 0.0 }],
                }
            }
            crate::scene::Mode::Landscape | crate::scene::Mode::Ocean | crate::scene::Mode::Alpenglow | crate::scene::Mode::Crimson | crate::scene::Mode::Lagoon | crate::scene::Mode::Sora | crate::scene::Mode::Ember => {
                let ocean = self.look.scene == crate::scene::Mode::Ocean;
                let sky = self.look.sky;
                let (xs, ys, oy) = vista_proj(aspect);
                let (zn, zf) = (0.5f32, 420.0f32);
                let q = zf / (zf - zn);
                let view_proj = [xs, 0.0, 0.0, 0.0, 0.0, ys, 0.0, 0.0, 0.0, oy, q, 1.0, 0.0, 0.0, -zn * q, 0.0];
                let nstr = self.look.normal_strength.unwrap_or(if ocean { 0.22 } else { 0.35 });
                let (mode, far, eye_h, mp, mr) = if ocean {
                    (2.0, crate::mesh::OCEAN_FAR, crate::mesh::OCEAN_EYE_HEIGHT, crate::mesh::OCEAN_MOON_POS, crate::mesh::OCEAN_MOON_RADIUS)
                } else {
                    (1.0, crate::mesh::TERRAIN_FAR, crate::mesh::EYE_HEIGHT, crate::mesh::MOON_POS, crate::mesh::MOON_RADIUS)
                };
                CameraCb {
                    view_proj,
                    eye_pos: [0.0, 0.0, 0.0, 0.0],
                    bg_top: rgba(self.look.bg_top.unwrap_or(sky.top)),
                    bg_bottom: rgba(self.look.bg_bottom.unwrap_or(sky.horizon)),
                    rim_color: with_a(self.look.rim_color.unwrap_or(sky.light), nstr),
                    screen: [sw, sh, 1.0 / sw, 1.0 / sh],
                    scene: [
                        match self.look.scene {
                            crate::scene::Mode::Alpenglow => 4.,
                            crate::scene::Mode::Crimson => 5.,
                            crate::scene::Mode::Ember => 7.,
                            crate::scene::Mode::Lagoon | crate::scene::Mode::Sora => 6.,
                            _ => mode,
                        },
                        crate::mesh::MOON_UV_TAG * 0.5,
                        far,
                        eye_h,
                    ],
                    moon: [self.vista.moon[0], self.vista.moon[1], self.vista.moon[2], mr],
                    // Today's real lunar phase (or the one pinned in Settings).
                    sun_dir: [self.look.sun_dir[0], self.look.sun_dir[1], self.look.sun_dir[2], 0.0],
                    sky_state: [sky.stars, sky.sun, 0.0, 0.0],
                    moon_base: [mp[0], mp[1], mp[2], 0.0],
                    clock: self.vista.clock,
                    clock_time: self.vista.clock_time,
                    fx: self.vista.fx,
                    body: [0.0, 1.0, 0.0, 0.0],
                    atmo: [0.0; 4],
                }
            }
        };
        self.write_cb(&self.cb_camera, &cam)
    }

    #[inline]
    fn write_cb<T: Copy>(&self, buf: &ID3D11Buffer, value: &T) -> windows::core::Result<()> {
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(buf, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
            core::ptr::copy_nonoverlapping(value as *const T as *const u8, mapped.pData as *mut u8, core::mem::size_of::<T>());
            self.ctx.Unmap(buf, 0);
        }
        Ok(())
    }

    /// Resize after a display change.
    pub fn resize(&mut self, framing: Framing) -> windows::core::Result<()> {
        let w = (framing.surface.right - framing.surface.left).max(1) as u32;
        let h = (framing.surface.bottom - framing.surface.top).max(1) as u32;
        self.framing = framing;
        if w != self.width || h != self.height {
            unsafe {
                self.ctx.OMSetRenderTargets(None, None);
                self.rtv = None;
                self.dsv = None;
                self.back = None;
                self.msaa_target = None;
                self.ctx.Flush();
                self.swap.ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
            }
            self.width = w;
            self.height = h;
            self.create_targets(self.look.scene)?;
        }
        self.write_camera()
    }

    pub fn start_preview(&mut self) -> windows::core::Result<()> {
        self.preview = Some(lock_screen::Preview::new(&self.device, self.framing.surface)?);
        Ok(())
    }

    /// Upload just the clock mask when its contents change. Motion stays on the GPU.
    pub fn display(&mut self, s: &Settings, motion: lock_screen::Motion, capture: bool) -> windows::core::Result<()> {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let stamp = clock::Stamp::new(t, s);
        let digital = s.scene.is_vista() && s.clock_style == clock::Style::Digital;
        let visible = !capture && ((s.clock && !digital) || self.preview.is_some());
        if visible && self.stamp != Some(stamp) {
            let data = self.face.rasterize(stamp);
            unsafe {
                self.ctx.UpdateSubresource(&self.clock_tex, 0, None, data.as_ptr().cast(), clock::WIDTH as u32, 0);
                self.ctx.GenerateMips(&self.clock_view);
            }
            self.stamp = Some(stamp);
        }
        let style = if !visible {
            0.0
        } else if s.clock_style == clock::Style::Pearl {
            2.0
        } else {
            1.0
        };
        let p = self.framing.primary;
        let surface = self.framing.surface;
        let display = [
            (p.left - surface.left) as f32,
            (p.top - surface.top) as f32,
            (p.right - p.left) as f32,
            (p.bottom - p.top) as f32,
            style,
            s.clock_size,
            motion.lift,
            motion.button,
            motion.accents[0], motion.accents[1], motion.accents[2], motion.accents[3],
        ];
        if self.last_display != Some(display) {
            self.write_cb(&self.cb_display, &display)?;
            self.last_display = Some(display);
        }
        Ok(())
    }

    fn draw(&self, uniforms: &FrameUniforms) -> windows::core::Result<()> {
        self.write_cb(&self.cb_frame, uniforms)?;
        unsafe {
            let c = &self.ctx;
            // Flip-model unbinds the back buffer after Present: rebind every frame.
            c.OMSetRenderTargets(Some(core::slice::from_ref(&self.rtv)), self.dsv.as_ref());
            if let Some(dsv) = &self.dsv {
                c.ClearDepthStencilView(dsv, D3D11_CLEAR_DEPTH.0 as u32, 1.0, 0);
            }
            // No colour clear: the background triangle writes every pixel (saves iGPU bandwidth).
            c.DrawIndexed(self.index_count, 0, 0);
            if let (Some(back), Some(ms)) = (&self.back, &self.msaa_target) {
                c.ResolveSubresource(back, 0, ms, 0, DXGI_FORMAT_B8G8R8A8_UNORM);
            }
        }
        Ok(())
    }

    /// Render and present one frame. Returns Err on device loss (caller rebuilds the renderer).
    /// Only an explicit readback allocates CPU image storage.
    #[inline]
    pub fn render(&mut self, uniforms: &FrameUniforms, motion: lock_screen::Motion, capture: bool) -> windows::core::Result<()> {
        let thumbnail = crate::settings_ui::pending() && !capture && self.preview.is_none();
        let mut frame = *uniforms;
        if thumbnail {
            frame._pad[0] = 1.;
        }
        self.draw(&frame)?;
        unsafe {
            let c = &self.ctx;
            if let Some(back) = &self.back {
                if capture {
                    // Never present this clock-free frame. Read our own primary viewport only.
                    let result = lock_screen::read_frame(&self.device, c, back, self.framing);
                    lock_screen::apply(result);
                    return Ok(());
                }
                if let Some(preview) = &mut self.preview {
                    if let Err(e) = preview.present(c, back, motion.opacity) {
                        crate::log(&format!("preview failed: {e}"));
                        self.preview = None;
                    }
                    return Ok(());
                }
                if thumbnail {
                    crate::settings_ui::thumbnail(lock_screen::read_frame(&self.device, c, back, self.framing)?);
                    if uniforms._pad[0] < 1. {
                        self.draw(uniforms)?;
                    }
                }
            }
            let hr = self.swap.Present(0, DXGI_PRESENT(0));
            if hr == DXGI_ERROR_DEVICE_REMOVED || hr == DXGI_ERROR_DEVICE_RESET {
                return Err(hr.into());
            }
            if flip_discard_occluded(hr) {
                // Not an error: the compositor says nobody can see us.
                return Ok(());
            }
        }
        Ok(())
    }
}

/// Highest supported sample count not above the request (colour and depth must both support it).
fn pick_msaa(device: &ID3D11Device, request: u32) -> u32 {
    for count in [8u32, 4, 2] {
        if count > request {
            continue;
        }
        let ok = |fmt| unsafe { device.CheckMultisampleQualityLevels(fmt, count).map(|q| q > 0).unwrap_or(false) };
        if ok(DXGI_FORMAT_B8G8R8A8_UNORM) && ok(DXGI_FORMAT_D24_UNORM_S8_UINT) {
            return count;
        }
    }
    1
}

fn albedo_key(look: &Look) -> String {
    match look.scene {
        crate::scene::Mode::Alpenglow => "alpenglow".into(),
        crate::scene::Mode::Lagoon | crate::scene::Mode::Sora | crate::scene::Mode::Ember => look.scene.name().into(),
        crate::scene::Mode::Crimson => "crimson".into(),
        crate::scene::Mode::Space => format!("body:{}", look.body.name()),
        crate::scene::Mode::Landscape | crate::scene::Mode::Ocean => "moon:1024".into(),
        crate::scene::Mode::Object | crate::scene::Mode::Sculpture(_) | crate::scene::Mode::Still | crate::scene::Mode::Moonveil | crate::scene::Mode::Opal => match &look.model_texture {
            Some(t) => format!("glb:{:p}", std::sync::Arc::as_ptr(t)),
            None => "none".into(),
        },
    }
}

/// Surface colour + second map for the current scene. 1x1 placeholders when unused.
fn make_albedo(
    device: &ID3D11Device,
    ctx: &ID3D11DeviceContext,
    look: &Look,
) -> windows::core::Result<(ID3D11ShaderResourceView, ID3D11ShaderResourceView)> {
    let white = || Renderer::texture_rect(device, 1, 1, &[vec![255u8, 255, 255, 255]]);
    let black = || Renderer::texture_rect(device, 1, 1, &[vec![0u8, 0, 0, 0]]);
    let upload = |img: &crate::imaging::Image| Renderer::texture_with_gpu_mips(device, ctx, img.width, img.height, &img.rgba);
    let body = match look.scene {
        crate::scene::Mode::Crimson | crate::scene::Mode::Lagoon | crate::scene::Mode::Sora | crate::scene::Mode::Ember => {
            let bytes: &[u8] = match look.scene {
                crate::scene::Mode::Lagoon => include_bytes!("../assets/wallpapers/Lagoon.png"),
                crate::scene::Mode::Sora => include_bytes!("../assets/wallpapers/Sora.png"),
                crate::scene::Mode::Ember => include_bytes!("../assets/wallpapers/Ember.png"),
                _ => include_bytes!("../assets/crimson.png"),
            };
            let img = crate::imaging::load_bytes(bytes,2048)
                .map_err(|e| windows::core::Error::new(windows::Win32::Foundation::E_FAIL,e))?;
            return Ok((upload(&img)?,black()?));
        }
        crate::scene::Mode::Alpenglow => {
            let img = crate::imaging::alpenglow()?;
            return Ok((Renderer::texture_rect(device, img.width, img.height, &[img.rgba])?, black()?));
        }
        crate::scene::Mode::Space => Some((look.body, 2048)),
        crate::scene::Mode::Landscape | crate::scene::Mode::Ocean => Some((crate::space::Body::Moon, 1024)),
        crate::scene::Mode::Object | crate::scene::Mode::Sculpture(_) | crate::scene::Mode::Still | crate::scene::Mode::Moonveil | crate::scene::Mode::Opal => None,
    };
    if let Some((b, edge)) = body {
        match crate::space::textures(b, edge) {
            Ok((c, aux)) => {
                let a = upload(&c)?;
                let x = match aux {
                    Some(img) => upload(&img)?,
                    None => black()?,
                };
                return Ok((a, x));
            }
            Err(e) => crate::log(&format!("{} maps failed: {e}", b.name())),
        }
        return Ok((white()?, black()?));
    }
    if let Some(t) = &look.model_texture {
        match crate::imaging::load_bytes(&t.bytes, 2048) {
            Ok(img) => return Ok((upload(&img)?, black()?)),
            Err(e) => crate::log(&format!("model texture failed: {e}")),
        }
    }
    Ok((white()?, black()?))
}

/// MatCap + normal map: the user's images when set and loadable, otherwise the procedural ones.
fn make_textures(
    device: &ID3D11Device,
    ctx: &ID3D11DeviceContext,
    look: &Look,
) -> windows::core::Result<(ID3D11ShaderResourceView, ID3D11ShaderResourceView)> {
    if look.scene.backdrop() {
        let empty = Renderer::texture_rect(device, 1, 1, &[vec![0; 4]])?;
        return Ok((empty.clone(), empty));
    }
    let matcap = match look.matcap.as_deref().map(crate::imaging::load) {
        Some(Ok(img)) => {
            crate::log(&format!("custom MatCap {}x{}", img.width, img.height));
            Renderer::texture_rect(device, img.width, img.height, &[img.rgba])?
        }
        other => {
            if let Some(Err(e)) = other {
                crate::log(&format!("custom MatCap failed, using built-in: {e}"));
            }
            let px = textures::build_matcap(look.material);
            Renderer::texture(device, textures::MATCAP_SIZE, &[px])?
        }
    };
    let normal = match look.normal_map.as_deref().map(crate::imaging::load) {
        Some(Ok(img)) => {
            crate::log(&format!("custom normal map {}x{}", img.width, img.height));
            Renderer::texture_with_gpu_mips(device, ctx, img.width, img.height, &img.rgba)?
        }
        other => {
            if let Some(Err(e)) = other {
                crate::log(&format!("custom normal map failed, using built-in: {e}"));
            }
            let mips = textures::build_normal_map();
            Renderer::texture(device, textures::NORMAL_SIZE, &mips)?
        }
    };
    Ok((matcap, normal))
}

fn rgba(c: [f32; 3]) -> [f32; 4] {
    [c[0], c[1], c[2], 1.0]
}

fn with_a(c: [f32; 3], a: f32) -> [f32; 4] {
    [c[0], c[1], c[2], a]
}

#[inline]
fn flip_discard_occluded(hr: windows::core::HRESULT) -> bool {
    // DXGI_STATUS_OCCLUDED
    hr == windows::core::HRESULT(0x087A_0001)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;

    #[test]
    fn compile_shaders() {
        compile(s!("vs_main"), s!("vs_4_0")).unwrap();
        compile(s!("ps_main"), s!("ps_4_0")).unwrap();
    }

    /// Needs an interactive Windows display. Set WALLPAPER_FRAMES to save snapshots.
    #[test]
    #[ignore]
    fn render_clock() -> windows::core::Result<()> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        }
        crate::register_class(windows::core::w!("BloodWallpaperSurface"), Some(crate::surface_proc))?;
        let window = crate::create_surface_window(None)?;
        let mut settings = Settings::default();
        let frame = |w, h| {
            let primary = RECT { left: 0, top: 0, right: w, bottom: h };
            Framing { primary, surface: primary }
        };
        let mut renderer = Renderer::new(window, frame(1600, 900), &Look::from_settings(&settings), 4, &crate::mesh::backdrop())?;
        assert_eq!(renderer.msaa(), 1);
        let mut u = FrameUniforms::default();
        u._pad[0] = 1.;
        for (name, w, h, preview) in
            [("desktop", 1600, 900, false), ("preview", 1600, 900, true), ("portrait", 720, 1280, true), ("wide", 1920, 800, false)]
        {
            renderer.resize(frame(w, h))?;
            settings.clock_seconds = name == "wide";
            let motion = if preview { lock_screen::Motion::reveal(0., true) } else { lock_screen::Motion::default() };
            renderer.display(&settings, motion, false)?;
            renderer.draw(&u)?;
            let shot =
                unsafe { lock_screen::read_frame(&renderer.device, &renderer.ctx, renderer.back.as_ref().unwrap(), renderer.framing)? };
            assert!(shot.pixels.chunks_exact(4).any(|p| p[0] > 215 && p[1] > 215 && p[2] > 215));
            if let Some(folder) = std::env::var_os("WALLPAPER_FRAMES") {
                shot.save(&PathBuf::from(folder).join(format!("{name}.png"))).unwrap();
            }
        }
        settings.clock_seconds = false;
        renderer.resize(frame(960, 540))?;
        for mode in crate::scene::Mode::ALL.into_iter().skip(1).chain([crate::scene::Mode::Alpenglow]) {
            settings.scene = mode;
            let (_, mesh, _) = crate::build_mesh(&settings);
            renderer.upload_mesh(&mesh)?;
            renderer.set_look(&Look::from_settings(&settings))?;
            assert_eq!(renderer.dsv.is_some(), !mode.backdrop());
            assert_eq!(renderer.msaa(), if renderer.dsv.is_some() { pick_msaa(&renderer.device, 4) } else { 1 });
            let interact = crate::vista::Interact::new(mode, None, None);
            renderer.set_vista(&crate::vista_state(&settings, &interact))?;
            let mut frames = Vec::new();
            for capture in [false, true] {
                renderer.display(&settings, lock_screen::Motion::default(), capture)?;
                renderer.draw(&u)?;
                frames.push(unsafe {
                    lock_screen::read_frame(&renderer.device, &renderer.ctx, renderer.back.as_ref().unwrap(), renderer.framing)?
                });
            }
            if let Some(folder) = std::env::var_os("WALLPAPER_FRAMES") {
                let path = PathBuf::from(folder).join(format!("{}.png", mode.name()));
                let frame = &frames[0];
                lock_screen::Frame { width: frame.width, height: frame.height, pixels: frame.pixels.clone() }.save(&path).unwrap();
            }
            let changes = frames[0].pixels.chunks_exact(4).zip(frames[1].pixels.chunks_exact(4)).filter(|(a, b)| a != b).count();
            assert!(changes > 1000, "{mode:?} clock missing");
            assert_eq!(&frames[0].pixels[960 * 400 * 4..], &frames[1].pixels[960 * 400 * 4..]);
        }
        let (opal, obj) = crate::pack::unpack(include_bytes!("../examples/Opal.wallpeper")).unwrap();
        renderer.resize(frame(1600,900))?;
        renderer.upload_mesh(&crate::mesh::obj(&obj.unwrap()).unwrap())?;
        renderer.set_look(&Look::from_settings(&opal))?;
        renderer.display(&opal, lock_screen::Motion::reveal(0.,true), false)?;
        renderer.draw(&u)?;
        let shot = unsafe { lock_screen::read_frame(&renderer.device, &renderer.ctx, renderer.back.as_ref().unwrap(), renderer.framing)? };
        if let Some(folder) = std::env::var_os("WALLPAPER_FRAMES") {
            shot.save(&PathBuf::from(folder).join("opal.png")).unwrap();
        }
        if let Some(path) = std::env::var_os("MOTION_DEMO") {
            use std::io::Write;
            let mut video = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
            renderer.resize(frame(1280, 720))?;
            for i in 0..240 {
                let t = i as f32 / 60.;
                let m = if t < 0.4 || t >= 3.58 { lock_screen::Motion::default() }
                    else if t < 2.8 { lock_screen::Motion::entrance((t-0.4)/0.86) }
                    else { lock_screen::Motion::reveal((t-2.8)/0.78, true) };
                let mut bytes = Vec::new();
                for layer in [lock_screen::Motion::default(), m] {
                    let mut u = FrameUniforms::default();
                    u._pad = [1., t];
                    let spin = layer.accents[3];
                    crate::vista::apply_spin(&mut u.model_matrix, t*0.65 + spin, 0.36*(t*1.4).sin()-spin*0.34);
                    renderer.display(&opal, layer, false)?;
                    renderer.draw(&u)?;
                    let shot = unsafe {lock_screen::read_frame(&renderer.device,&renderer.ctx,renderer.back.as_ref().unwrap(),renderer.framing)?};
                    if bytes.is_empty() { bytes = shot.pixels; }
                    else {
                        for (a,b) in bytes.iter_mut().zip(shot.pixels) {
                            *a = (*a as f32*(1.-m.opacity) + b as f32*m.opacity).round() as u8;
                        }
                    }
                    if m.opacity == 0. { break; }
                }
                video.write_all(&bytes).unwrap();
            }
        }
        if let Some(folder) = std::env::var_os("VEIL") {
            let dir=PathBuf::from(folder);
            let name = std::env::var("DEMO_NAME").unwrap_or_else(|_|"Moonveil".into());
            let (s, obj)=crate::pack::unpack(&std::fs::read(dir.join(format!("{name}.wallpeper"))).unwrap()).unwrap();
            let mesh = match obj { Some(data) => crate::mesh::obj(&data).unwrap(), None => crate::build_mesh(&s).1 };
            renderer.upload_mesh(&mesh)?;
            renderer.set_look(&Look::from_settings(&s))?;
            for (suffix,w,h,hide) in [("preview",1920,1080,false),("4K",3840,2160,true),("phone",1290,2796,true),("portrait",1080,2340,false)]{
                renderer.resize(frame(w,h))?;
                renderer.display(&s,lock_screen::Motion::default(),hide)?;
                renderer.draw(&u)?;
                let shot=unsafe {lock_screen::read_frame(&renderer.device,&renderer.ctx,renderer.back.as_ref().unwrap(),renderer.framing)?};
                shot.save(&dir.join(format!("{name}-{suffix}.png"))).unwrap();
            }
            if std::env::var_os("VEIL_VIDEO").is_some(){
                use std::io::Write;
                renderer.resize(frame(1280,720))?;
                renderer.display(&s,lock_screen::Motion::default(),false)?;
                let mut video=std::io::BufWriter::new(std::fs::File::create(dir.join("scratch/veil.bgra")).unwrap());
                for i in 0..180 {
                    u._pad[1]=i as f32/30.;
                    renderer.draw(&u)?;
                    let shot=unsafe {lock_screen::read_frame(&renderer.device,&renderer.ctx,renderer.back.as_ref().unwrap(),renderer.framing)?};
                    video.write_all(&shot.pixels).unwrap();
                }
            }
        }
        drop(renderer);
        unsafe {
            DestroyWindow(window)?;
            CoUninitialize();
        }
        Ok(())
    }
}
