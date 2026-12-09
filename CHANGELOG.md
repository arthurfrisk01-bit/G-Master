# Changelog

All notable changes to G-Master. Versions follow [Semantic Versioning](https://semver.org/).

## [1.0.0-alpha] - 2026-12-09

首次公开发布。alpha 阶段：能用，但接口与配置格式仍可能变，真机覆盖两台设备。
功能清单、真机证据与已知限制见 [release notes](docs/release-notes-1.0.0-alpha.md)。

### What is in it

- **Platform core** (`gm-core` / `gm-runtime` / `gm-render` / `gm-metrics` / `gm-config` /
  `gm-plugin` / `gm-sidecar` / `gm-usb` / `gm-web` / `gm-host` / `gm-json` / `gm-log`):
  device model and capability model, per-device worker with bounded queue and isolation,
  deterministic render engine, real system metrics for Linux and Windows, plugin
  discovery, stdio sidecar driver protocol v1, local JSON console.
- **Two real drivers, both external**: DeepCool SPARTACUS (L086) and DeepCool ASSASSIN V
  VISION (H623, 480x854 portrait, 180-degree mount handled in the plugin). They ship as
  sidecar plugins under `plugins/` and use the same manifest + protocol as any third-party
  driver; `crates/` contains no product knowledge and CI enforces that.
- **Command line** `cooler`: `doctor`, `list`, `runtime`, `studio`, `web`, `plugin new`,
  `plugin probe`, `config`, `selftest`.
- **Desktop workbench** (`apps/desktop/`, Tauri 2 + TypeScript + Vite): four pages, live
  preview, real metrics, runtime start/stop, login autostart, single instance, and an NSIS
  installer built on Linux for Windows (per-user install, WebView2 bootstrapper).
- **Docs**: architecture and invariants, device onboarding SOP with three verification
  levels, sidecar protocol v1, per-device protocol records, 15 ADRs.

### Removed

- The legacy Win32/GDI+ workbench (`cooler gui`). The Tauri app is the only desktop
  surface now; keeping a second hand-drawn GUI meant two implementations to maintain.
  The module (about 4.9k lines), the subcommand and its review screenshots are gone.

### Known limits

- Throughput is ~13.6 fps on real hardware against a 24 fps target; the bottleneck is
  per-pixel rendering and encoding in `gm-render`.
- The Windows installer works but the interaction latency / console-window fixes are not
  yet re-verified on hardware.
- No plugin sandbox, signing or permission declarations; no installer code signing.
- Multi-device concurrency is covered by mock tests only; fan, pump and RGB are out of scope.

### License

- Code: `GPL-3.0-or-later` with GPLv3 §7(b) attribution terms
  (`LICENSE-ADDITIONAL-TERMS.md`); derivative works stay open and keep "based on G-Master".
- Docs: CC BY 4.0 (`docs/LICENSE-DOCS.md`). Plugin skeletons and examples: MIT-0.
- Name and logo are not licensed: forks rename, see `TRADEMARK.md`.
