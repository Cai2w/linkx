//! D3D11 presentation: the decoder's NV12 surface is converted and scaled to the
//! flip-model swap chain by the GPU's fixed-function video processor in one Blt.
//! 开启增强后，仅在缩小时走独立的着色器通道，其他情况保持原来的单次视频处理。

use super::decoder::Decoded;
use super::enhance::{self, Enhancer};
use crate::config::Clarity;
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use windows::core::Interface;
use windows::Win32::Foundation::{BOOL, HWND, RECT};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

pub struct Renderer {
    pub device: ID3D11Device,
    vdev: ID3D11VideoDevice,
    vctx: ID3D11VideoContext,
    swapchain: IDXGISwapChain1,
    tearing: bool,
    /// Wait for vblank when presenting (switchable during the session).
    pub vsync: bool,
    size: (u32, u32),
    vp: Option<Vp>,
    clarity: Clarity,
    enhancer: Option<Enhancer>,
    clarity_failed: bool,
    notify_fallback: bool,
}

// SAFETY: The D3D11 device is configured with `ID3D11Multithread::SetMultithreadProtected(true)`
// and `Renderer` is uniquely owned by one thread at a time (created on the HWND owner thread so
// `CreateSwapChainForHwnd` runs same-thread, then transferred exclusively to `render_thread`).
unsafe impl Send for Renderer {}

struct Vp {
    en: ID3D11VideoProcessorEnumerator,
    vp: ID3D11VideoProcessor,
    out: ID3D11VideoProcessorOutputView,
    inputs: HashMap<(usize, u32), ID3D11VideoProcessorInputView>,
    in_size: (u32, u32),
    in_format: DXGI_FORMAT,
    // 非空时，视频处理器仅做颜色转换，保持有效画面原尺寸。
    rgb: Option<((u32, u32), ID3D11ShaderResourceView)>,
}

/// Largest rect with the video's aspect ratio centred in the client area.
pub fn fit(client: (u32, u32), video: (u32, u32)) -> RECT {
    let (cw, ch) = (client.0.max(1) as u64, client.1.max(1) as u64);
    let (vw, vh) = (video.0.max(1) as u64, video.1.max(1) as u64);
    let (w, h) = if cw * vh > ch * vw { (ch * vw / vh, ch) } else { (cw, cw * vh / vw) };
    let x = (cw - w) / 2;
    let y = (ch - h) / 2;
    RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 }
}

/// Like `fit`, but when the stream already has (almost) the size it would be scaled to, draw it
/// pixel for pixel: the host sizes the stream to the window, and a 0.2 % rescale blurs everything.
pub fn fit_exact(client: (u32, u32), video: (u32, u32)) -> RECT {
    let r = fit(client, video);
    let (fw, fh) = ((r.right - r.left) as i64, (r.bottom - r.top) as i64);
    let (vw, vh) = (video.0 as i64, video.1 as i64);
    if vw <= client.0 as i64 && vh <= client.1 as i64 && (fw - vw).abs() <= 8 && (fh - vh).abs() <= 8 {
        let x = (client.0 as i64 - vw) / 2;
        let y = (client.1 as i64 - vh) / 2;
        return RECT { left: x as i32, top: y as i32, right: (x + vw) as i32, bottom: (y + vh) as i32 };
    }
    r
}

impl Renderer {
    pub fn new(hwnd: HWND, size: (u32, u32), vsync: bool) -> Result<Self> {
        unsafe {
            let mut device = None;
            let mut ctx = None;
            let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut ctx),
            )
            .context("D3D11CreateDevice (video support)")?;
            let device = device.unwrap();
            let ctx = ctx.unwrap();
            super::log_crumb("d3d11_device_ok");
            // Media Foundation uses the device from its own threads.
            if let Ok(mt) = device.cast::<ID3D11Multithread>() {
                let _ = mt.SetMultithreadProtected(true);
            }
            if let Ok(d) = device.cast::<IDXGIDevice1>() {
                let _ = d.SetMaximumFrameLatency(1);
            }
            let vdev: ID3D11VideoDevice = device.cast()?;
            let vctx: ID3D11VideoContext = ctx.cast()?;

            let dxgi: IDXGIDevice = device.cast()?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let mut tearing = BOOL(0);
            if let Ok(f5) = factory.cast::<IDXGIFactory5>() {
                let _ = f5.CheckFeatureSupport(
                    DXGI_FEATURE_PRESENT_ALLOW_TEARING,
                    &mut tearing as *mut _ as *mut _,
                    std::mem::size_of::<BOOL>() as u32,
                );
            }
            let tearing = tearing.as_bool();
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.0.max(1),
                Height: size.1.max(1),
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                Flags: if tearing { DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32 } else { 0 },
                ..Default::default()
            };
            let swapchain = factory
                .CreateSwapChainForHwnd(&device, hwnd, &desc, None, None)
                .context("CreateSwapChainForHwnd")?;
            let _ = factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_WINDOW_CHANGES);
            super::log_crumb(&format!("swapchain_ok {}x{} tearing={}", desc.Width, desc.Height, tearing));

            Ok(Renderer {
                device, vdev, vctx, swapchain, tearing, vsync, size: (desc.Width, desc.Height), vp: None,
                clarity: Clarity::Off, enhancer: None, clarity_failed: false, notify_fallback: false,
            })
        }
    }

    pub fn set_clarity(&mut self, mode: Clarity) -> bool {
        if self.clarity == mode {
            return false;
        }
        self.clarity = mode;
        self.clarity_failed = false;
        if mode == Clarity::Off {
            self.release_buffers();
        }
        true
    }

    pub fn take_clarity_fallback(&mut self) -> bool {
        std::mem::take(&mut self.notify_fallback)
    }

    fn release_buffers(&mut self) {
        if let Some(enhancer) = &mut self.enhancer {
            enhancer.release_buffers();
        }
        if self.vp.as_ref().is_some_and(|vp| vp.rgb.is_some()) {
            self.vp = None;
        }
    }

    pub fn tearing(&self) -> bool {
        self.tearing
    }

    pub fn resize(&mut self, size: (u32, u32)) -> Result<()> {
        if size.0 == 0 || size.1 == 0 || size == self.size {
            return Ok(());
        }
        self.release_buffers();
        self.vp = None; // releases the back-buffer view
        unsafe {
            let flags = if self.tearing { DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING } else { DXGI_SWAP_CHAIN_FLAG(0) };
            self.swapchain.ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, flags).context("ResizeBuffers")?;
        }
        self.size = size;
        Ok(())
    }

    pub fn invalidate_inputs(&mut self) {
        self.release_buffers();
        if let Some(vp) = self.vp.as_mut() {
            vp.inputs.clear();
        }
    }

    unsafe fn ensure_vp(&mut self, in_size: (u32, u32), in_format: DXGI_FORMAT, convert: Option<(u32, u32)>) -> Result<()> {
        if self.vp.as_ref().is_some_and(|v| {
            v.in_size == in_size && v.in_format == in_format && v.rgb.as_ref().map(|r| r.0) == convert
        }) {
            return Ok(());
        }
        self.vp = None;
        let output = convert.unwrap_or(self.size);
        let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: DXGI_RATIONAL { Numerator: 60, Denominator: 1 },
            InputWidth: in_size.0,
            InputHeight: in_size.1,
            OutputFrameRate: DXGI_RATIONAL { Numerator: 60, Denominator: 1 },
            OutputWidth: output.0,
            OutputHeight: output.1,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
        };
        let en = self.vdev.CreateVideoProcessorEnumerator(&desc).context("CreateVideoProcessorEnumerator")?;
        let vp = self.vdev.CreateVideoProcessor(&en, 0).context("CreateVideoProcessor")?;
        let (back, rgb) = if let Some(size) = convert {
            let tex = enhance::surface(&self.device, size, DXGI_FORMAT_B8G8R8A8_UNORM)?;
            let read = enhance::read_view(&self.device, &tex)?;
            (tex, Some((size, read)))
        } else {
            (self.swapchain.GetBuffer(0)?, None)
        };
        let ovd = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
        };
        let mut out = None;
        self.vdev.CreateVideoProcessorOutputView(&back, &en, &ovd, Some(&mut out)).context("CreateVideoProcessorOutputView")?;

        let v = &self.vctx;
        v.VideoProcessorSetStreamFrameFormat(&vp, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
        v.VideoProcessorSetStreamAutoProcessingMode(&vp, 0, false);
        if let Ok(v1) = v.cast::<ID3D11VideoContext1>() {
            // BGRA: the canvas of 4:4:4 region updates, in the screen's colours already.
            let stream = match in_format {
                DXGI_FORMAT_B8G8R8A8_UNORM => DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
                _ => DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
            };
            v1.VideoProcessorSetStreamColorSpace1(&vp, 0, stream);
            v1.VideoProcessorSetOutputColorSpace1(&vp, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709);
        } else {
            // YCbCr_Matrix = BT.709 (bit 2), Nominal_Range = 16-235 (bits 4-5 = 1); BGRA ignores both
            // (RGB_Range, bit 1: 0-255).
            let stream = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: (1 << 2) | (1 << 4) };
            let output = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 };
            v.VideoProcessorSetStreamColorSpace(&vp, 0, &stream);
            v.VideoProcessorSetOutputColorSpace(&vp, &output);
        }
        let black = D3D11_VIDEO_COLOR { Anonymous: D3D11_VIDEO_COLOR_0 { RGBA: D3D11_VIDEO_COLOR_RGBA { R: 0.0, G: 0.0, B: 0.0, A: 1.0 } } };
        v.VideoProcessorSetOutputBackgroundColor(&vp, false, &black);
        v.VideoProcessorSetOutputTargetRect(&vp, false, None);

        self.vp = Some(Vp { en, vp, out: out.unwrap(), inputs: HashMap::new(), in_size, in_format, rgb });
        Ok(())
    }

    fn blit(&mut self, d: &Decoded, td: &D3D11_TEXTURE2D_DESC, video: (u32, u32), dst: RECT, convert: bool) -> Result<()> {
        unsafe {
            self.ensure_vp((td.Width, td.Height), td.Format, convert.then_some(video))?;
            let vp = self.vp.as_mut().unwrap();

            let key = (d.texture.as_raw() as usize, d.index);
            if !vp.inputs.contains_key(&key) {
                if vp.inputs.len() > 64 {
                    vp.inputs.clear();
                }
                let ivd = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                    FourCC: 0,
                    ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: d.index },
                    },
                };
                let mut view = None;
                self.vdev
                    .CreateVideoProcessorInputView(&d.texture, &vp.en, &ivd, Some(&mut view))
                    .context("CreateVideoProcessorInputView")?;
                vp.inputs.insert(key, view.unwrap());
            }
            let input = vp.inputs[&key].clone();

            // Coded size can exceed the picture (e.g. 1080 coded as 1088).
            let src = RECT {
                left: 0,
                top: 0,
                right: video.0.min(td.Width) as i32,
                bottom: video.1.min(td.Height) as i32,
            };
            self.vctx.VideoProcessorSetStreamSourceRect(&vp.vp, 0, true, Some(&src));
            self.vctx.VideoProcessorSetStreamDestRect(&vp.vp, 0, true, Some(&dst));

            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                OutputIndex: 0,
                InputFrameOrField: 0,
                PastFrames: 0,
                FutureFrames: 0,
                ppPastSurfaces: std::ptr::null_mut(),
                pInputSurface: ManuallyDrop::new(Some(input)),
                ppFutureSurfaces: std::ptr::null_mut(),
                ppPastSurfacesRight: std::ptr::null_mut(),
                pInputSurfaceRight: ManuallyDrop::new(None),
                ppFutureSurfacesRight: std::ptr::null_mut(),
            };
            let r = self.vctx.VideoProcessorBlt(&vp.vp, &vp.out, 0, std::slice::from_ref(&stream));
            ManuallyDrop::drop(&mut stream.pInputSurface);
            r.context("VideoProcessorBlt")
        }
    }

    fn enhanced(&mut self, d: &Decoded, td: &D3D11_TEXTURE2D_DESC, src: (u32, u32), rect: RECT, size: (u32, u32)) -> Result<()> {
        if self.enhancer.is_none() {
            self.enhancer = Some(Enhancer::new(&self.device)?);
        }
        let enhancer = self.enhancer.as_mut().unwrap();
        enhancer.prepare(src, size, || Ok(unsafe { self.swapchain.GetBuffer(0)? }))?;
        let input = if td.Format == DXGI_FORMAT_B8G8R8A8_UNORM && (td.Width, td.Height) == src && td.ArraySize == 1 {
            // 4:4:4 局部更新已经合成为可直接采样的 BGRA 画布。
            enhancer.canvas_view(&d.texture)?
        } else {
            // 解码器的 NV12 / AYUV 纹理可能不允许直接采样。复用原有色彩转换，排除编码补齐区。
            let full = RECT { left: 0, top: 0, right: src.0 as i32, bottom: src.1 as i32 };
            self.blit(d, td, src, full, true)?;
            self.vp.as_ref().and_then(|vp| vp.rgb.as_ref()).context("缺少颜色转换输出")?.1.clone()
        };
        self.enhancer.as_ref().unwrap().draw(&input, rect, self.clarity);
        Ok(())
    }

    /// Draws a decoded picture (`video` = picture size) letterboxed into the window and presents.
    pub fn draw(&mut self, d: &Decoded, video: (u32, u32)) -> Result<()> {
        let mut td = D3D11_TEXTURE2D_DESC::default();
        unsafe { d.texture.GetDesc(&mut td) };
        let rect = fit_exact(self.size, video);
        let size = ((rect.right - rect.left) as u32, (rect.bottom - rect.top) as u32);
        let src = (video.0.min(td.Width), video.1.min(td.Height));
        if self.clarity != Clarity::Off && !self.clarity_failed && crate::clarity::shrinking(src, size) {
            if let Err(e) = self.enhanced(d, &td, src, rect, size) {
                // 增强失败不能触发上层的 4:4:4 降级重连，同一帧立即重试普通显示。
                super::log_crumb(&format!("画面增强已回退：{e:#}"));
                self.clarity_failed = true;
                self.notify_fallback = true;
                self.release_buffers();
                self.blit(d, &td, video, rect, false)?;
            }
        } else {
            self.release_buffers();
            self.blit(d, &td, video, rect, false)?;
        }
        unsafe {
            let (interval, flags) = if self.vsync {
                (1, DXGI_PRESENT(0))
            } else if self.tearing {
                (0, DXGI_PRESENT_ALLOW_TEARING)
            } else {
                (0, DXGI_PRESENT(0))
            };
            self.swapchain.Present(interval, flags).ok().context("Present")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clarity_follows_the_fitted_picture_instead_of_window_state() {
        let scaled = |client, video| {
            let r = fit_exact(client, video);
            let dst = ((r.right - r.left) as u32, (r.bottom - r.top) as u32);
            (dst, crate::clarity::shrinking(video, dst))
        };
        assert_eq!(scaled((2560, 1358), (2560, 1440)), ((2414, 1358), true));
        assert_eq!(scaled((2560, 1440), (2560, 1440)), ((2560, 1440), false));
        assert_eq!(scaled((2560, 1440), (3840, 2160)), ((2560, 1440), true));
        assert_eq!(scaled((2560, 1358), (2412, 1356)), ((2412, 1356), false));
        assert_eq!(scaled((2560, 1440), (1920, 1080)), ((2560, 1440), false));
    }
}
