//! # gm-host
//!
//! The composition root: the one place that knows every implementation crate
//! and assembles them into a runnable host.
//!
//! ```text
//! config.toml        ─┐
//! user plugins/      ─┼─▶ Host { Config, Catalog, DriverRegistry }
//! bundled plugins/   ─┘
//! ```
//!
//! Design rules:
//!
//! 1. **One assembly order.** Plugins are discovered before config validation,
//!    because config may name a plugin scene/theme.
//! 2. **No in-process device drivers.** Every real driver is a plugin (a
//!    sidecar process). The release ships some plugins in a *bundled* plugin
//!    directory next to the executable; they go through exactly the same
//!    discovery, manifest checks and registry arbitration as user plugins, and
//!    nothing here names them. A user plugin with the same id overrides a
//!    bundled one.
//! 3. **Errors are explicit.** Invalid config fails loading; broken plugins are
//!    reported but do not block the host.
//!
//! ```no_run
//! use gm_host::{Host, HostOptions};
//!
//! let host = Host::load(HostOptions::default()).unwrap();
//! println!("{} scenes", host.catalog.scene_names().len());
//! let registry = host.driver_registry(true, false);
//! println!("drivers: {:?}", registry.names());
//! ```

use std::fmt;
use std::path::{Path, PathBuf};

use gm_core::device::{DeviceDescriptor, UsbId};
use gm_core::driver::DriverRegistry;

/// Inputs for [`Host::load`]. `None` means "use the platform default".
#[derive(Clone, Debug, Default)]
pub struct HostOptions {
    pub config: Option<PathBuf>,
    /// User plugin directory (`--plugin-dir`, else `GMASTER_PLUGIN_DIR`, else
    /// the per-OS data dir).
    pub plugin_dir: Option<PathBuf>,
    /// Bundled plugin directory (else `GMASTER_BUNDLED_PLUGIN_DIR`, else
    /// `<exe dir>/../plugins` when it exists). Lower priority than `plugin_dir`.
    pub bundled_plugin_dir: Option<PathBuf>,
}

/// A fully assembled host: resolved config, content catalog, plugins, drivers.
pub struct Host {
    /// Config file that was read (or defaults when the file was absent).
    pub loaded: gm_config::Loaded,
    /// Built-in + plugin scenes and themes.
    pub catalog: gm_render::Catalog,
    /// Discovered plugin manifests from every plugin directory (merged).
    pub plugins: gm_plugin::PluginSet,
    /// User plugin directory.
    pub plugin_dir: Option<PathBuf>,
    /// Bundled plugin directory, when one exists.
    pub bundled_plugin_dir: Option<PathBuf>,
    /// Discovery and registration errors (non-fatal).
    pub plugin_errors: Vec<gm_plugin::PluginError>,
    /// Driver plugins resolved to an executable, ready to register.
    pub sidecar_drivers: Vec<gm_sidecar::SidecarFactory>,
    /// Set only by [`Host::load_lenient`]; strict loading returns the error.
    pub config_error: Option<gm_config::ConfigError>,
}

impl fmt::Debug for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Host")
            .field("config_path", &self.loaded.path)
            .field("plugin_dirs", &self.plugins.roots)
            .field("scenes", &self.catalog.scene_names())
            .field("themes", &self.catalog.theme_names())
            .field("plugins", &self.plugins.manifests.len())
            .field("sidecar_drivers", &self.sidecar_drivers.len())
            .field("config_error", &self.config_error)
            .finish()
    }
}

/// One enumerated USB device, with the descriptor drivers are matched against.
#[derive(Clone, Debug)]
pub struct UsbCandidate {
    pub device: gm_usb::UsbDevice,
    pub descriptor: DeviceDescriptor,
}

impl UsbCandidate {
    /// A selector for one physical location. Never pass serials on the command line.
    pub fn device_path(&self) -> String {
        let usb = &self.descriptor.usb;
        format!(
            "{:04x}:{:04x}:{}:{}",
            usb.vid, usb.pid, self.device.bus, self.device.ports
        )
    }
}

impl Host {
    /// Discover plugins, build the catalog, then load and validate config against
    /// that catalog. A config parse/validation error is fatal; plugin errors are
    /// not.
    pub fn load(options: HostOptions) -> Result<Self, gm_config::ConfigError> {
        let host = Self::load_lenient(options);
        match host.config_error.clone() {
            Some(error) => Err(error),
            None => Ok(host),
        }
    }

    /// Like [`Host::load`], but a config error falls back to defaults and is
    /// stored in `config_error`. Diagnostics and `config init/reset` need this:
    /// a broken config must still be inspectable and repairable.
    pub fn load_lenient(options: HostOptions) -> Self {
        let config_path = options.config.clone();
        let plugin_dir = options.plugin_dir.or_else(gm_plugin::default_dir);
        let bundled_plugin_dir = options
            .bundled_plugin_dir
            .or_else(gm_plugin::bundled_dir)
            // The same directory twice would report every plugin as shadowed.
            .filter(|bundled| Some(bundled) != plugin_dir.as_ref());
        let roots: Vec<PathBuf> = plugin_dir
            .iter()
            .chain(bundled_plugin_dir.iter())
            .cloned()
            .collect();
        let plugins = gm_plugin::discover_all(&roots);

        let mut catalog = gm_render::Catalog::builtin();
        let mut plugin_errors = plugins.errors.clone();
        plugin_errors.extend(plugins.register_content(&mut catalog));
        let (sidecar_drivers, sidecar_errors) = gm_sidecar::from_plugins(&plugins);
        plugin_errors.extend(sidecar_errors);
        let (loaded, config_error) = match gm_config::load_from_with(config_path.clone(), &catalog)
        {
            Ok(loaded) => (loaded, None),
            Err(error) => (
                gm_config::Loaded {
                    config: gm_config::Config::default(),
                    warnings: vec![error.to_string()],
                    path: config_path,
                    missing: true,
                },
                Some(error),
            ),
        };
        Self {
            loaded,
            catalog,
            plugins,
            plugin_dir,
            bundled_plugin_dir,
            plugin_errors,
            sidecar_drivers,
            config_error,
        }
    }

    pub fn config(&self) -> &gm_config::Config {
        &self.loaded.config
    }

    /// User plugin directory.
    pub fn plugin_dir(&self) -> Option<&Path> {
        self.plugin_dir.as_deref()
    }

    /// Every plugin directory that was scanned, highest priority first.
    pub fn plugin_dirs(&self) -> &[PathBuf] {
        &self.plugins.roots
    }

    /// Print non-fatal plugin problems to stderr. CLI frontends call this once.
    pub fn report_plugin_errors(&self) {
        for error in &self.plugin_errors {
            eprintln!("插件: {error}");
        }
    }

    pub fn plugin_summary(&self) -> String {
        self.plugins.summary()
    }

    /// Build a driver registry for a session.
    ///
    /// `real` registers every driver plugin that resolved to an executable —
    /// that is the only source of real drivers. `mock` adds the in-memory mock.
    /// A mock run passes `real = false`, so it stays in-process and never
    /// starts a third-party process.
    ///
    /// Registration order (plugins, then mock) only breaks exact confidence
    /// ties; the registry picks by confidence.
    pub fn driver_registry(&self, real: bool, mock: bool) -> DriverRegistry {
        let mut registry = DriverRegistry::new();
        if real {
            for factory in &self.sidecar_drivers {
                registry.register(Box::new(factory.clone()));
            }
        }
        if mock {
            registry.register(Box::new(gm_core::mock::MockFactory::any()));
        }
        registry
    }

    /// Driver plugins discovered in the plugin directories.
    pub fn sidecar_drivers(&self) -> &[gm_sidecar::SidecarFactory] {
        &self.sidecar_drivers
    }

    /// Plugin directory each registered driver came from (for diagnostics).
    pub fn driver_sources(&self) -> Vec<(String, PathBuf)> {
        self.sidecar_drivers
            .iter()
            .map(|factory| {
                let dir = self
                    .plugins
                    .manifests
                    .iter()
                    .find(|manifest| manifest.id == factory.id())
                    .and_then(|manifest| manifest.dir.as_ref())
                    .and_then(|dir| dir.parent())
                    .map(Path::to_path_buf)
                    .unwrap_or_default();
                (factory.id().to_string(), dir)
            })
            .collect()
    }

    /// Whether this build can enumerate USB devices (`gm-usb`).
    ///
    /// Opening devices is not the host's job: each driver plugin opens its own
    /// device from the descriptor it receives.
    pub fn usb_backend_enabled() -> bool {
        gm_usb::backend_available()
    }

    /// Enumerate USB devices and turn each into a descriptor for matching.
    pub fn usb_candidates() -> Result<Vec<UsbCandidate>, gm_usb::Error> {
        Ok(gm_usb::list()?
            .into_iter()
            .map(|device| UsbCandidate {
                descriptor: descriptor_of(&device),
                device,
            })
            .collect())
    }
}

/// Platform mapping from an enumerated USB device to a `DeviceDescriptor`.
/// Interface 0 by default; a driver that needs another interface decides that
/// itself after `connect`.
pub fn descriptor_of(device: &gm_usb::UsbDevice) -> DeviceDescriptor {
    let descriptor = DeviceDescriptor::new(
        UsbId::new(device.vid, device.pid),
        device.manufacturer.clone().unwrap_or_default(),
        device.product.clone().unwrap_or_default(),
        0,
    );
    match &device.serial {
        Some(serial) => descriptor.with_serial(serial.clone()),
        None => descriptor,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const THEME: &str = r##"
id = "acme.synthwave"
name = "Synthwave"
version = "1.0.0"
kind = "theme"
api_version = 1

[theme]
background_top = "#0b0221"
background_bottom = "#1a0b2e"
panel = "#20123a"
panel_raised = "#2a1850"
panel_border = "#3d2a66"
text = "#f5e9ff"
text_muted = "#b9a6d9"
text_faint = "#7c6a9e"
accent = "#ff2fb3"
temp = "#ff8a5c"
memory = "#7aa2ff"
fan = "#b388ff"
good = "#6fe39a"
warn = "#ffc857"
track = "#2d2145"
"##;

    const SCENE: &str = r##"
id = "acme.station"
name = "Station"
version = "1.0.0"
kind = "scene"
api_version = 1

[scene]
title = "ACME STATION"

[[tile]]
label = "CPU"
metric = "cpu_percent"
"##;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gm-host-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_plugin(root: &Path, name: &str, manifest: &str) {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(gm_plugin::MANIFEST), manifest).unwrap();
    }

    #[test]
    fn assembles_plugins_before_config_validation() {
        let root = temp_dir("assemble");
        let plugins = root.join("plugins");
        fs::create_dir_all(&plugins).unwrap();
        write_plugin(&plugins, "acme.synthwave", THEME);
        write_plugin(&plugins, "acme.station", SCENE);
        let config_path = root.join("config.toml");
        fs::write(
            &config_path,
            "version = 1\n[display]\nscene = \"acme.station\"\ntheme = \"acme.synthwave\"\n",
        )
        .unwrap();

        let host = Host::load(HostOptions {
            config: Some(config_path),
            plugin_dir: Some(plugins),
            bundled_plugin_dir: Some(root.join("no-bundled")),
        })
        .unwrap();
        assert_eq!(host.config().display.scene, "acme.station");
        assert_eq!(host.config().display.theme, "acme.synthwave");
        assert!(host.catalog.has_scene("acme.station"));
        assert!(host.catalog.has_theme("acme.synthwave"));
        assert!(host.plugin_errors.is_empty());
        assert_eq!(host.plugins.manifests.len(), 2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn broken_plugins_do_not_block_the_host() {
        let root = temp_dir("broken");
        let plugins = root.join("plugins");
        fs::create_dir_all(&plugins).unwrap();
        write_plugin(&plugins, "acme.synthwave", THEME);
        write_plugin(&plugins, "acme.broken", "id = \"no-dot\"\n");
        let host = Host::load(HostOptions {
            config: None,
            plugin_dir: Some(plugins),
            bundled_plugin_dir: Some(root.join("no-bundled")),
        })
        .unwrap();
        assert!(host.catalog.has_theme("acme.synthwave"));
        assert!(!host.plugin_errors.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn lenient_load_keeps_the_error_for_repair_paths() {
        let root = temp_dir("lenient");
        let config_path = root.join("config.toml");
        fs::write(&config_path, "[display]\nscene = \"missing\"\n").unwrap();
        let host = Host::load_lenient(HostOptions {
            config: Some(config_path),
            plugin_dir: Some(root.join("no-plugins")),
            bundled_plugin_dir: Some(root.join("no-bundled")),
        });
        assert!(host.config_error.is_some());
        assert_eq!(host.config().display.scene, "dashboard");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn invalid_config_is_fatal() {
        let root = temp_dir("bad-config");
        let config_path = root.join("config.toml");
        fs::write(&config_path, "[display]\nscene = \"missing\"\n").unwrap();
        let error = Host::load(HostOptions {
            config: Some(config_path),
            plugin_dir: Some(root.join("no-plugins")),
            bundled_plugin_dir: Some(root.join("no-bundled")),
        })
        .unwrap_err();
        assert!(error.to_string().contains("不是已知场景"), "{error}");
        fs::remove_dir_all(root).unwrap();
    }

    const DRIVER: &str = r#"
id = "acme.demo"
name = "Demo Panel"
version = "1.0.0"
kind = "driver"
api_version = 1

[driver]
executable = "bin/demo"
match_any = true
"#;

    #[test]
    fn sidecar_drivers_are_discovered_but_opt_in() {
        let root = temp_dir("sidecar");
        let plugins = root.join("plugins");
        write_plugin(&plugins, "acme.demo", DRIVER);
        std::fs::create_dir_all(plugins.join("acme.demo/bin")).unwrap();
        std::fs::write(plugins.join("acme.demo/bin/demo"), b"#!/bin/sh\n").unwrap();

        let host = Host::load(HostOptions {
            config: None,
            plugin_dir: Some(plugins.clone()),
            bundled_plugin_dir: Some(root.join("no-bundled")),
        })
        .unwrap();
        assert_eq!(host.sidecar_drivers().len(), 1, "{:?}", host.plugin_errors);
        assert_eq!(host.sidecar_drivers()[0].id(), "acme.demo");

        // A mock registry stays plugin-free; real drivers come only from plugins.
        assert_eq!(
            host.driver_registry(false, true).names(),
            vec!["mock"],
            "mock 运行不应启动第三方进程"
        );
        assert_eq!(host.driver_registry(true, false).names(), vec!["acme.demo"]);
        assert_eq!(
            host.driver_registry(true, true).names(),
            vec!["acme.demo", "mock"]
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn broken_sidecar_does_not_block_the_host() {
        let root = temp_dir("sidecar-broken");
        let plugins = root.join("plugins");
        write_plugin(&plugins, "acme.demo", DRIVER); // executable never created
        let host = Host::load(HostOptions {
            config: None,
            plugin_dir: Some(plugins.clone()),
            bundled_plugin_dir: Some(root.join("no-bundled")),
        })
        .unwrap();
        assert!(host.sidecar_drivers().is_empty());
        assert!(
            host.plugin_errors
                .iter()
                .any(|error| error.message.contains("无法解析")),
            "{:?}",
            host.plugin_errors
        );
        // Plugin failure is non-fatal: the catalog and config still load.
        assert!(host.driver_registry(true, false).names().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn no_plugins_means_no_real_drivers() {
        let root = temp_dir("no-drivers");
        let host = Host::load(HostOptions {
            config: None,
            plugin_dir: Some(root.join("no-plugins")),
            bundled_plugin_dir: Some(root.join("no-bundled")),
        })
        .unwrap();
        // 宿主没有任何内置真实驱动：真实驱动只来自插件。
        assert!(host.driver_registry(true, false).names().is_empty());
        assert_eq!(host.driver_registry(false, true).names(), vec!["mock"]);
        assert_eq!(host.driver_registry(true, true).names(), vec!["mock"]);
        assert!(Host::usb_backend_enabled());
        fs::remove_dir_all(root).unwrap();
    }

    fn write_driver(root: &Path, id: &str) {
        let manifest = DRIVER.replace("acme.demo", id);
        write_plugin(root, id, &manifest);
        fs::create_dir_all(root.join(id).join("bin")).unwrap();
        fs::write(root.join(id).join("bin/demo"), b"#!/bin/sh\n").unwrap();
    }

    #[test]
    fn bundled_plugins_load_and_user_plugins_override_them() {
        let root = temp_dir("bundled");
        let user = root.join("user");
        let bundled = root.join("bundled");
        write_driver(&bundled, "acme.demo");
        write_driver(&bundled, "acme.other");
        write_driver(&user, "acme.demo");

        let host = Host::load(HostOptions {
            config: None,
            plugin_dir: Some(user.clone()),
            bundled_plugin_dir: Some(bundled.clone()),
        })
        .unwrap();
        assert!(host.plugin_errors.is_empty(), "{:?}", host.plugin_errors);
        assert_eq!(host.plugin_dirs(), &[user.clone(), bundled.clone()]);
        assert_eq!(
            host.driver_registry(true, false).names(),
            vec!["acme.demo", "acme.other"]
        );
        // 同 id：用户目录覆盖附带目录，可执行文件来自用户目录。
        let demo = host
            .sidecar_drivers()
            .iter()
            .find(|factory| factory.id() == "acme.demo")
            .unwrap();
        assert!(
            demo.executable().starts_with(user.canonicalize().unwrap()),
            "{}",
            demo.executable().display()
        );
        assert_eq!(host.plugins.shadowed, vec![bundled.join("acme.demo")]);
        let sources = host.driver_sources();
        assert_eq!(
            sources,
            vec![
                ("acme.demo".to_string(), user.clone()),
                ("acme.other".to_string(), bundled.clone()),
            ]
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn same_directory_twice_is_scanned_once() {
        let root = temp_dir("same-dir");
        let plugins = root.join("plugins");
        write_driver(&plugins, "acme.demo");
        let host = Host::load(HostOptions {
            config: None,
            plugin_dir: Some(plugins.clone()),
            bundled_plugin_dir: Some(plugins.clone()),
        })
        .unwrap();
        assert_eq!(host.plugin_dirs(), &[plugins]);
        assert!(host.plugins.shadowed.is_empty());
        assert!(host.bundled_plugin_dir.is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn descriptors_from_usb_keep_absent_serials_absent() {
        let device = gm_usb::UsbDevice {
            vid: 0x1209,
            pid: 0x0001,
            manufacturer: Some("Acme".into()),
            product: Some("TestPanel".into()),
            ..Default::default()
        };
        let descriptor = descriptor_of(&device);
        assert_eq!(descriptor.usb, UsbId::new(0x1209, 0x0001));
        assert_eq!(descriptor.vendor, "Acme");
        assert_eq!(descriptor.model, "TestPanel");
        assert!(descriptor.serial.is_none());
    }
}
