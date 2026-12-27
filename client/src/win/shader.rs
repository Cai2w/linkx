use anyhow::{anyhow, Context, Result};
use windows::core::PCSTR;
use windows::Win32::Graphics::Direct3D::{Fxc::D3DCompile, ID3DBlob};

pub(super) unsafe fn compile(source: &str, entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    let (mut code, mut errors) = (None, None);
    let r = D3DCompile(
        source.as_ptr().cast(),
        source.len(),
        PCSTR::null(),
        None,
        None,
        entry,
        target,
        0,
        0,
        &mut code,
        Some(&mut errors),
    );
    let bytes = |b: &ID3DBlob| std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec();
    if let Err(e) = r {
        let msg = errors.map(|b| String::from_utf8_lossy(&bytes(&b)).into_owned());
        return Err(anyhow!("编译显示着色器失败：{e} {}", msg.unwrap_or_default()));
    }
    Ok(bytes(&code.context("未生成着色器字节码")?))
}
