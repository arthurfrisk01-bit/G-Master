//! 共享渲染辅助：主题解析、场景渲染为 JPEG、诊断用假 JPEG。

use crate::flags::{flag, has};

/// 主题解析：`--theme` > 配置文件 > dark；`--midnight` 作为旧别名保留。
pub(crate) fn resolve_theme(
    rest: &[String],
    config: &gm_config::Config,
    catalog: &gm_render::Catalog,
) -> Result<gm_render::Theme, String> {
    if has(rest, "--midnight") {
        return catalog
            .theme("midnight")
            .ok_or_else(|| "内置主题 `midnight` 缺失".to_string());
    }
    let name = flag(rest, "--theme").unwrap_or_else(|| config.display.theme.clone());
    catalog.theme(&name).ok_or_else(|| {
        format!(
            "未知主题 `{name}`，可选: {}",
            catalog.theme_names().join(", ")
        )
    })
}

/// 供运行时链路复用的渲染入口：一份采样 → JPEG。
pub(crate) fn render_jpeg(
    scene: &str,
    sample: &gm_render::Sample,
    width: u32,
    height: u32,
    quality: u8,
    theme: &gm_render::Theme,
    catalog: &gm_render::Catalog,
) -> Result<Vec<u8>, String> {
    let canvas = catalog
        .render(scene, gm_render::Size::new(width, height), sample, theme)
        .ok_or_else(|| {
            format!(
                "未知场景 `{scene}`，可选: {}",
                catalog.scene_names().join(", ")
            )
        })?;
    canvas
        .encode_jpeg(quality)
        .map_err(|e| format!("渲染帧编码失败: {e}"))
}

/// 生成一个结构合法的假 JPEG（SOI + 确定性伪随机字节），用于打通分包逻辑。
pub(crate) fn fake_jpeg(len: usize, seed: u32) -> Vec<u8> {
    let len = len.max(64);
    let mut out = Vec::with_capacity(len);
    out.extend_from_slice(&[0xFF, 0xD8]);
    let mut x = seed | 1;
    while out.len() < len {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        out.push((x >> 24) as u8);
    }
    out.truncate(len);
    out
}
