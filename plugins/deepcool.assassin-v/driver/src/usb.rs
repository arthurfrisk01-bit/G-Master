//! 本插件的 USB 传输：nusb（纯 Rust，Windows 上直接走已绑定的 WinUSB，不依赖 libusb DLL）。
//!
//! 这一层只做两件事：
//! 1. 把 [`crate::transport::Transport`] 实现成真正的 bulk/control 收发；
//! 2. 枚举设备，给出"能不能打开、端点对不对"的体检结果。

use std::collections::HashMap;
use std::time::Duration;

use crate::error::{Error, Result};
use crate::transport::{ControlRequest, Identity, Transport};
use nusb::descriptors::TransferType;
use nusb::transfer::{
    Buffer, Bulk, ControlIn, ControlType, Direction, In, Out, Recipient, TransferError,
};
use nusb::{DeviceInfo, Interface, MaybeFuture};

fn dev_err(ctx: &'static str, e: nusb::Error) -> Error {
    Error::Transport(format!("{ctx}: {e}"))
}

fn io_err(op: &'static str, e: TransferError, timeout: Duration) -> Error {
    match e {
        TransferError::Cancelled => Error::Timeout {
            op,
            millis: timeout.as_millis() as u64,
        },
        // 端点停住 / 拔线是传输层问题，不是驱动逻辑错误：映射成 transport，
        // 运行时才会按"链路断了"处理（SOP §6.2 的错误码表）。
        TransferError::Stall => Error::Transport("endpoint stalled".into()),
        TransferError::Disconnected => Error::Transport("device disconnected".into()),
        TransferError::InvalidArgument => {
            Error::Transport("invalid argument (endpoint address / transfer type mismatch)".into())
        }
        other => Error::Transport(format!("{op}: {other}")),
    }
}

/// 端点体检结果。
#[derive(Clone, Debug)]
pub struct EndpointSummary {
    pub address: u8,
    pub direction: &'static str,
    pub transfer: &'static str,
    pub max_packet: usize,
}

#[derive(Clone, Debug)]
pub struct InterfaceSummary {
    pub number: u8,
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
    pub endpoints: Vec<EndpointSummary>,
}

/// 不打开设备就能拿到的信息。
#[derive(Clone, Debug)]
pub struct DeviceSummary {
    pub identity: Identity,
    pub bus: String,
    pub ports: String,
    pub speed: &'static str,
}

fn speed_name(speed: Option<nusb::Speed>) -> &'static str {
    match speed {
        Some(nusb::Speed::Low) => "1.5M",
        Some(nusb::Speed::Full) => "12M",
        Some(nusb::Speed::High) => "480M",
        Some(nusb::Speed::Super) => "5G",
        Some(nusb::Speed::SuperPlus) => "10G+",
        _ => "?",
    }
}

fn summarize(info: &DeviceInfo) -> DeviceSummary {
    DeviceSummary {
        identity: Identity {
            vid: info.vendor_id(),
            pid: info.product_id(),
            serial: info.serial_number().map(str::to_owned),
            product: info.product_string().map(str::to_owned),
            manufacturer: info.manufacturer_string().map(str::to_owned),
        },
        bus: info.bus_id().to_string(),
        ports: info
            .port_chain()
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join("."),
        speed: speed_name(info.speed()),
    }
}

/// 枚举所有 USB 设备（不打开，不需要权限）。
pub fn list() -> Result<Vec<DeviceSummary>> {
    let devices = nusb::list_devices()
        .wait()
        .map_err(|e| dev_err("list_devices", e))?;
    let mut out: Vec<DeviceSummary> = devices.map(|d| summarize(&d)).collect();
    out.sort_by_key(|d| (d.identity.vid, d.identity.pid));
    Ok(out)
}

/// 一条真正打开的通道。
pub struct NusbTransport {
    identity: Identity,
    iface: Interface,
    out_eps: HashMap<u8, nusb::Endpoint<Bulk, Out>>,
    in_eps: HashMap<u8, nusb::Endpoint<Bulk, In>>,
}

impl NusbTransport {
    fn out_endpoint(&mut self, address: u8) -> Result<&mut nusb::Endpoint<Bulk, Out>> {
        if !self.out_eps.contains_key(&address) {
            let ep = self
                .iface
                .endpoint::<Bulk, Out>(address)
                .map_err(|e| dev_err("open out endpoint", e))?;
            self.out_eps.insert(address, ep);
        }
        Ok(self.out_eps.get_mut(&address).expect("just inserted"))
    }

    fn in_endpoint(&mut self, address: u8) -> Result<&mut nusb::Endpoint<Bulk, In>> {
        if !self.in_eps.contains_key(&address) {
            let ep = self
                .iface
                .endpoint::<Bulk, In>(address)
                .map_err(|e| dev_err("open in endpoint", e))?;
            self.in_eps.insert(address, ep);
        }
        Ok(self.in_eps.get_mut(&address).expect("just inserted"))
    }
}

impl Transport for NusbTransport {
    fn identity(&self) -> &Identity {
        &self.identity
    }

    fn write_bulk(&mut self, endpoint: u8, data: &[u8], timeout: Duration) -> Result<usize> {
        let ep = self.out_endpoint(endpoint)?;
        let completion = ep.transfer_blocking(Buffer::from(data), timeout);
        completion
            .status
            .map_err(|e| io_err("bulk_out", e, timeout))?;
        Ok(completion.actual_len)
    }

    fn read_bulk(&mut self, endpoint: u8, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        let ep = self.in_endpoint(endpoint)?;
        // USB IN 传输的请求长度必须是 max packet size 的非零整数倍。
        let mps = ep.max_packet_size().max(1);
        let want = buf.len().max(mps).div_ceil(mps) * mps;
        let completion = ep.transfer_blocking(Buffer::new(want), timeout);
        completion
            .status
            .map_err(|e| io_err("bulk_in", e, timeout))?;
        let n = completion.actual_len.min(buf.len());
        buf[..n].copy_from_slice(&completion.buffer[..n]);
        Ok(n)
    }

    fn control_in(
        &mut self,
        request: ControlRequest,
        buf: &mut [u8],
        timeout: Duration,
    ) -> Result<usize> {
        let data = self
            .iface
            .control_in(
                ControlIn {
                    control_type: ControlType::Vendor,
                    recipient: Recipient::Device,
                    request: request.request,
                    value: request.value,
                    index: request.index,
                    length: buf.len() as u16,
                },
                timeout,
            )
            .wait()
            .map_err(|e| io_err("control_in", e, timeout))?;
        let n = data.len().min(buf.len());
        buf[..n].copy_from_slice(&data[..n]);
        Ok(n)
    }
}

/// 打开结果：通道 + 体检信息。
pub struct Opened {
    pub transport: NusbTransport,
    pub summary: DeviceSummary,
    pub interfaces: Vec<InterfaceSummary>,
    /// 从开始枚举到声明接口完成的耗时（毫秒）。
    pub open_ms: u128,
}

/// 按 VID/PID（可加序列号）打开第一台匹配的设备，并声明 `interface` 号。
pub fn open(vid: u16, pid: u16, serial: Option<&str>, interface: u8) -> Result<Opened> {
    let started = std::time::Instant::now();
    let devices = nusb::list_devices()
        .wait()
        .map_err(|e| dev_err("list_devices", e))?;

    let info = devices
        .into_iter()
        .find(|d| {
            d.vendor_id() == vid
                && d.product_id() == pid
                && serial.map_or(true, |s| d.serial_number() == Some(s))
        })
        .ok_or_else(|| Error::Device(format!("未找到设备 {vid:04X}:{pid:04X}")))?;

    let summary = summarize(&info);
    let device = info.open().wait().map_err(|e| dev_err("open", e))?;
    let iface = device
        .claim_interface(interface)
        .wait()
        .map_err(|e| dev_err("claim_interface", e))?;

    let interfaces = collect_interfaces(&iface);
    let open_ms = started.elapsed().as_millis();

    let transport = NusbTransport {
        identity: summary.identity.clone(),
        iface,
        out_eps: HashMap::new(),
        in_eps: HashMap::new(),
    };

    Ok(Opened {
        transport,
        summary,
        interfaces,
        open_ms,
    })
}

fn collect_interfaces(iface: &Interface) -> Vec<InterfaceSummary> {
    let mut out = Vec::new();
    for desc in iface.descriptors() {
        let endpoints = desc
            .endpoints()
            .map(|ep| EndpointSummary {
                address: ep.address(),
                direction: match ep.direction() {
                    Direction::In => "IN",
                    Direction::Out => "OUT",
                },
                transfer: match ep.transfer_type() {
                    TransferType::Bulk => "Bulk",
                    TransferType::Interrupt => "Interrupt",
                    TransferType::Isochronous => "Isochronous",
                    TransferType::Control => "Control",
                },
                max_packet: ep.max_packet_size(),
            })
            .collect();
        out.push(InterfaceSummary {
            number: desc.interface_number(),
            class: desc.class(),
            subclass: desc.subclass(),
            protocol: desc.protocol(),
            endpoints,
        });
    }
    out
}
