use super::{Cache, Temperatures};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

pub(super) fn latest() -> Temperatures {
    static FEED: OnceLock<Arc<Cache>> = OnceLock::new();
    let cache = FEED.get_or_init(|| {
        let slot = Arc::new(Mutex::new(None));
        let Some(file) = std::env::var_os("GMASTER_SENSOR_PORT_FILE").map(PathBuf::from) else {
            return slot;
        };
        let writer = Arc::clone(&slot);
        let _ = std::thread::Builder::new()
            .name("thermal-feed".into())
            .spawn(move || loop {
                while let Some(addr) = endpoint(&file) {
                    let _ = subscribe(addr, &writer);
                    std::thread::sleep(Duration::from_secs(5));
                }
                std::thread::sleep(Duration::from_secs(60));
            });
        slot
    });
    cache
        .lock()
        .ok()
        .and_then(|x| *x)
        .filter(|(at, _)| at.elapsed() < Duration::from_secs(6))
        .map(|(_, sample)| sample)
        .unwrap_or_default()
}

fn endpoint(path: &std::path::Path) -> Option<SocketAddr> {
    let mut buf = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(4096)
        .read_to_string(&mut buf)
        .ok()?;
    let config = gm_json::parse(&buf).ok()?;
    let addr: SocketAddr = config
        .get("pubUrl")?
        .as_str()?
        .strip_prefix("tcp://")?
        .parse()
        .ok()?;
    (addr.ip().is_loopback() && addr.port() != 0).then_some(addr)
}

// Minimal ZMTP 3.0 NULL SUB: only subscribe to the numeric telemetry topic.
fn subscribe(addr: SocketAddr, slot: &Cache) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    let invalid = || Error::from(ErrorKind::InvalidData);
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(1))?;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.set_write_timeout(Some(Duration::from_secs(1)))?;
    let mut greeting = [0; 64];
    greeting[0] = 255;
    greeting[8] = 1;
    greeting[9] = 127;
    greeting[10] = 3;
    greeting[12..16].copy_from_slice(b"NULL");
    s.write_all(&greeting)?;
    s.read_exact(&mut greeting)?;
    if greeting[10] != 3 || &greeting[12..16] != b"NULL" {
        return Err(invalid());
    }
    s.write_all(b"\x04\x19\x05READY\x0bSocket-Type\0\0\0\x03SUB")?;
    loop {
        let mut header = [0; 2];
        s.read_exact(&mut header)?;
        let len = if header[0] & 2 == 0 {
            u64::from(header[1])
        } else {
            let mut bytes = [0; 8];
            bytes[0] = header[1];
            s.read_exact(&mut bytes[1..])?;
            u64::from_be_bytes(bytes)
        };
        if len > 65536 {
            return Err(invalid());
        }
        let mut payload = vec![0; len as usize];
        s.read_exact(&mut payload)?;
        if header[0] & 4 != 0 {
            if payload.starts_with(b"\x05READY") {
                s.write_all(b"\0\x09\x01sdkData#")?;
            }
            continue;
        }
        if let Some(sample) = std::str::from_utf8(&payload).ok().and_then(parse) {
            if let Ok(mut entry) = slot.lock() {
                *entry = Some((Instant::now(), sample));
            }
        }
    }
}
fn parse(message: &str) -> Option<Temperatures> {
    let data = gm_json::parse(message.strip_prefix("sdkData#")?.trim_end_matches('\0')).ok()?;
    let read = |key: &str, field: &str| data.get(key)?.get(field)?.as_f64().map(|v| v as f32);
    let temp = |key| read(key, "temperature").filter(|t| *t > 0.0 && *t <= 150.0);
    Some(Temperatures {
        cpu: temp("cpu"),
        gpu: temp("gpu"),
        usage: read("gpu", "usage").filter(|u| (0.0..=100.0).contains(u)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_feed() {
        let v = parse(r#"sdkData#{"cpu":{"temperature":46},"gpu":{"usage":21,"temperature":200}}"#)
            .unwrap();
        assert_eq!(v.cpu, Some(46.0));
        assert_eq!(v.gpu, None);
        assert_eq!(v.usage, Some(21.0));
        assert!(parse("other#{}").is_none());
    }
    #[test]
    #[ignore = "requires an explicit GMASTER_SENSOR_PORT_FILE and running local publisher"]
    fn local_feed() {
        for _ in 0..25 {
            let t = latest();
            if let (Some(cpu), Some(gpu)) = (t.cpu, t.gpu) {
                println!("CPU {cpu} GPU {gpu} usage {:?}", t.usage);
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        panic!("no readings");
    }
}
