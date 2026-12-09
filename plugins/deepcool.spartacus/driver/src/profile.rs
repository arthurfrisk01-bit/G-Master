//! 设备档案（profile）。
//!
//! 一个 profile 描述"这个 VID/PID 的屏长什么样、走哪两个端点、用哪套协议"。
//! 新设备接入 = 加一条表项 + （必要时）加一个协议实现，不改管道。

/// 面板像素格式。显示器屏基本都是 JPEG 直通，所以第一版只做这一种。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelFormat {
    /// 设备自带 JPEG 解码器，主机只负责压缩后传输。
    Jpeg,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Panel {
    pub width: u16,
    pub height: u16,
    pub format: PanelFormat,
}

impl Panel {
    pub const fn jpeg(width: u16, height: u16) -> Self {
        Self {
            width,
            height,
            format: PanelFormat::Jpeg,
        }
    }
}

/// 一对 bulk 端点。`out` 主机→设备，`in` 设备→主机。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndpointPair {
    pub out: u8,
    pub in_: u8,
}

impl EndpointPair {
    pub const fn new(out: u8, in_: u8) -> Self {
        Self { out, in_ }
    }
}

/// 协议族。型号之间只差端点和面板参数时，共用一个协议实现。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtocolKind {
    /// DeepCool L086：512 字节定长包（`Start` / `trans` / `DCLdfinish`）。
    /// 已在 SPARTACUS 真机上抓包确认。
    L086,
    /// DeepCool 48 字节命令帧（`AA 2E .. 'H' 'I' 'D' 'C' sum16`）。
    /// 仅用于 MYSTIQUE 参考，未在真机确认。
    DeepCool48,
}

#[derive(Clone, Copy, Debug)]
pub struct Profile {
    pub vid: u16,
    pub pid: u16,
    pub vendor: &'static str,
    pub model: &'static str,
    pub protocol: ProtocolKind,
    /// 命令 / 状态端点。
    pub command: EndpointPair,
    /// 传感器或画面推送端点；设备不推数据时为 `None`。
    pub stream: Option<EndpointPair>,
    pub panel: Panel,
    /// 单次 bulk 写的最大字节数（不是 max packet size）。
    pub chunk: usize,
    /// 端点单包上限，用于分片和带宽估算。
    pub max_packet: usize,
    /// 是否已在真机上确认过协议。false 表示"参数来自同类产品推断"。
    pub verified: bool,
}

impl Profile {
    /// 一帧图像按其体积估算的传输时间下限（毫秒）。
    pub fn transfer_ms(&self, payload_len: usize) -> u64 {
        if self.max_packet == 0 {
            return 0;
        }
        payload_len.div_ceil(self.max_packet) as u64
    }
}

/// 已知设备表。加设备就从这里开始。
pub static PROFILES: &[Profile] = &[
    // DeepCool SPARTACUS（带 LCD 的水冷/风冷屏）。
    // 端点、分辨率、包大小与帧格式均来自真机 USBPcap 抓包：
    // 0x04 是 46 字节通用命令通道，0x02 是 512 字节图像流，画面为 480x480 JPEG。
    Profile {
        vid: 0x3633,
        pid: 0x0027,
        vendor: "DeepCool",
        model: "SPARTACUS",
        protocol: ProtocolKind::L086,
        command: EndpointPair::new(0x04, 0x83),
        stream: Some(EndpointPair::new(0x02, 0x81)),
        panel: Panel::jpeg(480, 480),
        // 图像流的一帧被切成 512 字节的 USB 传输单元（其中 505 字节是图像数据）。
        chunk: 512,
        max_packet: 512,
        verified: true,
    },
    // 同厂参考型号：DeepCool MYSTIQUE，协议已被公开逆向，用于对照。
    Profile {
        vid: 0x3633,
        pid: 0x0009,
        vendor: "DeepCool",
        model: "MYSTIQUE",
        protocol: ProtocolKind::DeepCool48,
        command: EndpointPair::new(0x01, 0x81),
        stream: None,
        panel: Panel::jpeg(480, 640),
        chunk: 64,
        max_packet: 512,
        verified: false,
    },
];

pub fn profiles() -> &'static [Profile] {
    PROFILES
}

pub fn lookup(vid: u16, pid: u16) -> Option<&'static Profile> {
    PROFILES.iter().find(|p| p.vid == vid && p.pid == pid)
}

/// 同厂商是否有已登记型号。用于对未知 PID 给出"这是 DeepCool 设备，
/// 但这一款还没登记"的更有用的提示，而不是一句 not found。
pub fn vendor_known(vid: u16) -> Option<&'static str> {
    PROFILES.iter().find(|p| p.vid == vid).map(|p| p.vendor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_hits_known_device() {
        let p = lookup(0x3633, 0x0027).expect("SPARTACUS 应已登记");
        assert_eq!(p.model, "SPARTACUS");
        assert_eq!(p.protocol, ProtocolKind::L086);
        assert_eq!(p.command, EndpointPair::new(0x04, 0x83));
        assert_eq!(p.stream, Some(EndpointPair::new(0x02, 0x81)));
        assert!(p.verified);
    }

    #[test]
    fn lookup_misses_unknown_pid() {
        assert!(lookup(0x3633, 0xFFFF).is_none());
        assert_eq!(vendor_known(0x3633), Some("DeepCool"));
    }

    #[test]
    fn transfer_estimate_counts_packets() {
        let p = lookup(0x3633, 0x0027).unwrap();
        // 33 KB 的帧 / 512 字节包 = 66 包
        assert_eq!(p.transfer_ms(33 * 1024), 66);
        assert_eq!(p.transfer_ms(0), 0);
    }
}
