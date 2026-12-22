use super::{Device, DeviceStats, Runtime, RuntimeStatus};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Fleet {
    pub desired: bool,
    streams: BTreeMap<String, Runtime>,
    next_scan: Option<Instant>,
}

impl Fleet {
    pub fn running(&mut self) -> bool {
        self.streams.values_mut().any(Runtime::running)
    }

    pub fn pause_for_install(&mut self) {
        for stream in self.streams.values_mut() {
            stream.stop();
        }
        self.streams.clear();
        self.next_scan = None;
    }

    pub fn stop(&mut self) {
        self.desired = false;
        self.pause_for_install();
    }

    pub fn reload(&mut self, key: &str) {
        if let Some(mut stream) = self.streams.remove(key) {
            stream.stop();
        }
        self.next_scan = None;
    }

    pub fn lines(&self) -> Vec<String> {
        self.streams
            .iter()
            .flat_map(|(key, stream)| {
                stream.lines().into_iter().map(move |line| {
                    if self.streams.len() > 1 {
                        format!("{} · {line}", &key[..8])
                    } else {
                        line
                    }
                })
            })
            .collect()
    }

    pub fn due(&self) -> bool {
        self.desired && self.next_scan.is_none_or(|at| Instant::now() >= at)
    }

    pub fn reconcile(
        &mut self,
        devices: Vec<Device>,
        defaults: &gm_config::Config,
        path: Option<&std::path::PathBuf>,
    ) {
        self.next_scan = Some(Instant::now() + Duration::from_secs(5));
        for device in devices {
            if !matches!(device.confidence.as_deref(), Some("Medium" | "High" | "Verified")) {
                continue;
            }
            let stream = self
                .streams
                .entry(device.key.clone())
                .or_insert_with(Runtime::new);
            if stream.running() || Instant::now() < stream.retry_at {
                continue;
            }
            let profile = device
                .settings
                .as_ref()
                .and_then(|_| super::profile_path(&device.key).ok());
            let settings = device
                .settings
                .unwrap_or_else(|| super::Settings::from(defaults));
            stream.desired = true;
            if let Err(error) = stream.start(
                &settings.scene,
                settings.fps,
                settings.quality,
                profile.as_ref().or(path),
                Some(&device.target),
            ) {
                stream.log(&error);
                stream.last_error = Some(error);
                stream.retry_at = Instant::now() + Duration::from_secs(5);
            }
        }
    }

    pub fn status(&mut self, started: Instant) -> RuntimeStatus {
        let mut out = RuntimeStatus {
            desired: self.desired,
            host_uptime_secs: started.elapsed().as_secs(),
            ..Default::default()
        };
        for (key, stream) in &mut self.streams {
            let status = stream.status(started);
            if status.running {
                out.running = true;
                out.pid = out.pid.or(status.pid);
                out.scene = status.scene;
                out.uptime_secs = out.uptime_secs.max(status.uptime_secs);
                out.fps += status.fps;
                out.frames += status.frames;
            } else if status.last_error.is_some() {
                out.last_error = status.last_error;
            }
            out.device_stats.insert(
                key.clone(),
                DeviceStats {
                    running: status.running,
                    fps: status.fps,
                    frames: status.frames,
                },
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_pause_preserves_user_intent() {
        for desired in [true, false] {
            let mut fleet = Fleet {
                desired,
                ..Default::default()
            };
            fleet.streams.insert("first-key".into(), Runtime::new());
            fleet.streams.insert("second-key".into(), Runtime::new());
            fleet.reload("first-key");
            assert!(fleet.streams.contains_key("second-key"));
            fleet.pause_for_install();
            assert!(fleet.streams.is_empty());
            assert_eq!(fleet.due(), desired);
            fleet.stop();
            assert!(!fleet.due());
        }
    }
}
