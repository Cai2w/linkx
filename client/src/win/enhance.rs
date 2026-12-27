//! 在显卡上分两次做 Lanczos 3，再按所选档位增强亮度细节。
//! 中间纹理和采样表只在尺寸改变时重建，两个增强档共用同一组资源。
use super::shader::compile;
use crate::clarity::lanczos3;
use crate::config::Clarity;
use anyhow::{Context, Result};
use windows::core::s;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;

type Size = (u32, u32);
const SHADERS: &str = include_str!("clarity.hlsl");

pub(super) fn surface(device: &ID3D11Device, size: Size, format: DXGI_FORMAT) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: size.0,
        Height: size.1,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        ..Default::default()
    };
    let mut tex = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut tex))? };
    tex.context("无法创建增强画面纹理")
}

pub(super) fn read_view(device: &ID3D11Device, tex: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView> {
    let mut view = None;
    unsafe { device.CreateShaderResourceView(tex, None, Some(&mut view))? };
    view.context("无法读取画面纹理")
}

fn target(device: &ID3D11Device, tex: &ID3D11Texture2D) -> Result<ID3D11RenderTargetView> {
    let mut view = None;
    unsafe { device.CreateRenderTargetView(tex, None, Some(&mut view))? };
    view.context("无法创建画面输出视图")
}

fn table(device: &ID3D11Device, src: u32, dst: u32) -> Result<ID3D11ShaderResourceView> {
    let (rows, data) = lanczos3(src, dst);
    let desc = D3D11_TEXTURE2D_DESC {
        Width: dst,
        Height: rows,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_IMMUTABLE,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        ..Default::default()
    };
    let init = D3D11_SUBRESOURCE_DATA { pSysMem: data.as_ptr().cast(), SysMemPitch: dst * 16, SysMemSlicePitch: 0 };
    let mut tex = None;
    unsafe { device.CreateTexture2D(&desc, Some(&init), Some(&mut tex))? };
    read_view(device, &tex.context("无法创建采样表")?)
}

struct Pass {
    read: ID3D11ShaderResourceView,
    write: ID3D11RenderTargetView,
    weights: ID3D11ShaderResourceView,
}

impl Pass {
    fn new(device: &ID3D11Device, size: Size, format: DXGI_FORMAT, src: u32, dst: u32) -> Result<Self> {
        let tex = surface(device, size, format)?;
        Ok(Self { read: read_view(device, &tex)?, write: target(device, &tex)?, weights: table(device, src, dst)? })
    }
}

struct Buffers {
    src: Size,
    dst: Size,
    horizontal: Pass,
    vertical: Pass,
    output: ID3D11RenderTargetView,
    // 局部更新的前后画布可能交换，视图持有资源引用，不能跨连接复用。
    inputs: Vec<(ID3D11Texture2D, ID3D11ShaderResourceView)>,
}

pub(super) struct Enhancer {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    x: ID3D11PixelShader,
    y: ID3D11PixelShader,
    light: ID3D11PixelShader,
    adaptive: ID3D11PixelShader,
    buffers: Option<Buffers>,
}

impl Enhancer {
    pub fn new(device: &ID3D11Device) -> Result<Self> {
        unsafe {
            let mut vs = None;
            device.CreateVertexShader(&compile(SHADERS, s!("vs"), s!("vs_4_0"))?, None, Some(&mut vs))?;
            let pixel = |name| -> Result<ID3D11PixelShader> {
                let mut ps = None;
                device.CreatePixelShader(&compile(SHADERS, name, s!("ps_4_0"))?, None, Some(&mut ps))?;
                ps.context("无法创建画面增强着色器")
            };
            Ok(Self {
                device: device.clone(),
                ctx: device.GetImmediateContext()?,
                vs: vs.context("无法创建顶点着色器")?,
                x: pixel(s!("resizeX"))?,
                y: pixel(s!("resizeY"))?,
                light: pixel(s!("lightPS"))?,
                adaptive: pixel(s!("adaptivePS"))?,
                buffers: None,
            })
        }
    }

    pub fn release_buffers(&mut self) {
        self.buffers = None;
    }

    pub fn prepare(&mut self, src: Size, dst: Size, back: impl FnOnce() -> Result<ID3D11Texture2D>) -> Result<()> {
        if self.buffers.as_ref().is_some_and(|b| b.src == src && b.dst == dst) {
            return Ok(());
        }
        self.release_buffers();
        let device = &self.device;
        self.buffers = Some(Buffers {
            src,
            dst,
            // 第一遍保留负权重造成的超出范围的值，第二遍再量化为八位颜色。
            horizontal: Pass::new(device, (dst.0, src.1), DXGI_FORMAT_R16G16B16A16_FLOAT, src.0, dst.0)?,
            vertical: Pass::new(device, dst, DXGI_FORMAT_B8G8R8A8_UNORM, src.1, dst.1)?,
            output: target(device, &back()?)?,
            inputs: Vec::new(),
        });
        Ok(())
    }

    pub fn canvas_view(&mut self, tex: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView> {
        let views = &mut self.buffers.as_mut().context("尚未准备输出纹理")?.inputs;
        if let Some((_, view)) = views.iter().find(|(t, _)| t == tex) {
            return Ok(view.clone());
        }
        if views.len() >= 2 {
            views.clear();
        }
        let view = read_view(&self.device, tex)?;
        views.push((tex.clone(), view.clone()));
        Ok(view)
    }

    pub fn draw(&self, input: &ID3D11ShaderResourceView, rect: RECT, mode: Clarity) {
        let b = self.buffers.as_ref().expect("先准备增强画面");
        let (x, y) = (&b.horizontal, &b.vertical);
        let ctx = &self.ctx;
        unsafe {
            let pass = |ps: &ID3D11PixelShader,
                        src: &ID3D11ShaderResourceView,
                        weights: Option<&ID3D11ShaderResourceView>,
                        dst: &ID3D11RenderTargetView,
                        pos: (i32, i32),
                        size: Size| {
                ctx.PSSetShader(ps, None);
                ctx.PSSetShaderResources(0, Some(&[Some(src.clone()), weights.cloned()]));
                ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                    TopLeftX: pos.0 as f32,
                    TopLeftY: pos.1 as f32,
                    Width: size.0 as f32,
                    Height: size.1 as f32,
                    MinDepth: 0.0,
                    MaxDepth: 1.0,
                }]));
                ctx.OMSetRenderTargets(Some(&[Some(dst.clone())]), None);
                ctx.Draw(3, 0);
                ctx.OMSetRenderTargets(None, None);
            };
            ctx.IASetInputLayout(None);
            ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs, None);
            ctx.RSSetState(None);
            ctx.OMSetBlendState(None, None, u32::MAX);
            ctx.OMSetDepthStencilState(None, 0);
            pass(&self.x, input, Some(&x.weights), &x.write, (0, 0), (b.dst.0, b.src.1));
            pass(&self.y, &x.read, Some(&y.weights), &y.write, (0, 0), b.dst);
            ctx.ClearRenderTargetView(&b.output, &[0.0, 0.0, 0.0, 1.0]);
            let sharp = if mode == Clarity::Adaptive { &self.adaptive } else { &self.light };
            pass(sharp, &y.read, None, &b.output, (rect.left, rect.top), b.dst);
            ctx.PSSetShaderResources(0, Some(&[None, None]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0};

    // 用系统软件光栅器覆盖 D3DCompile、资源绑定、黑边和静止画面切档，无需显卡或远程连接。
    #[test]
    fn warp_preserves_letterbox_and_changes_only_the_picture() -> Result<()> {
        unsafe {
            let mut device = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
            let device = device.unwrap();
            let mut filter = Enhancer::new(&device)?;
            let ctx = device.GetImmediateContext()?;
            let format = DXGI_FORMAT_B8G8R8A8_UNORM;
            let src = surface(&device, (64, 32), format)?;
            let back = surface(&device, (68, 34), format)?;
            let mut data = vec![[80u8, 80, 80, 255]; 64 * 32];
            for row in data.chunks_exact_mut(64) {
                row[32..].fill([160, 160, 160, 255]);
            }
            ctx.UpdateSubresource(&src, 0, None, data.as_ptr().cast(), 64 * 4, 0);
            filter.prepare((64, 32), (60, 30), || Ok(back.clone()))?;
            filter.prepare((64, 32), (60, 30), || panic!("同尺寸不应重建缓冲区"))?;
            let view = filter.canvas_view(&src)?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            back.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            device.CreateTexture2D(&desc, None, Some(&mut staging))?;
            let staging = staging.unwrap();
            let render = |mode| -> Result<Vec<u8>> {
                filter.draw(&view, RECT { left: 4, top: 2, right: 64, bottom: 32 }, mode);
                ctx.CopyResource(&staging, &back);
                let mut map = D3D11_MAPPED_SUBRESOURCE::default();
                ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
                let row = (map.pData as *const u8).add(16 * map.RowPitch as usize);
                let pixels = std::slice::from_raw_parts(row, 68 * 4).to_vec();
                ctx.Unmap(&staging, 0);
                for (x, pixel) in pixels.chunks_exact(4).enumerate() {
                    match x {
                        0..=3 | 64.. => assert_eq!(pixel, [0, 0, 0, 255]),
                        4..=23 => assert_eq!(pixel, [80, 80, 80, 255]),
                        44..=63 => assert_eq!(pixel, [160, 160, 160, 255]),
                        _ => {}
                    }
                }
                Ok(pixels)
            };
            let light = render(Clarity::Light)?;
            assert_ne!(render(Clarity::Adaptive)?, light);
            assert_eq!(render(Clarity::Light)?, light);
            filter.release_buffers();
            assert!(filter.buffers.is_none());
        }
        Ok(())
    }
}
