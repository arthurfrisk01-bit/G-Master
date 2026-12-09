//! Registries for scenes and themes.
//!
//! The renderer does not know a fixed list of names. Built-ins are registered
//! once at startup, and future content packs register into the same catalog —
//! there is no second "official" path. Lookups are linear over a handful of
//! entries, which is faster than a hash map at this size and keeps the
//! dependency count at zero.

use std::fmt;
use std::sync::Arc;

use crate::canvas::Canvas;
use crate::geom::Size;
use crate::layout::Widget;
use crate::sample::Sample;
use crate::scene_spec::SceneSpec;
use crate::scenes;
use crate::theme::Theme;

/// Builds a widget tree for a scene. `Send + Sync` so a catalog can live in the
/// web server and be shared with the render thread.
pub type SceneBuilder = Arc<dyn Fn(&Theme) -> Box<dyn Widget> + Send + Sync>;

const MAX_ID_LEN: usize = 64;

/// Registry failure. Registration happens once at startup, so this is a
/// programming/plugin-manifest error, not a per-frame condition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CatalogError {
    /// Two entries use the same id.
    Duplicate(String),
    /// An id must be `[A-Za-z0-9._-]{1,64}`.
    InvalidId(String),
    /// A theme came from a plugin with an incomplete palette.
    InvalidTheme(String),
    /// A declarative scene spec failed validation.
    InvalidScene(String),
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duplicate(id) => write!(f, "重复的 id `{id}`"),
            Self::InvalidId(id) => write!(
                f,
                "非法 id `{id}`：只允许字母、数字、`.`、`_`、`-`，长度 1..={MAX_ID_LEN}"
            ),
            Self::InvalidTheme(message) => write!(f, "主题无效: {message}"),
            Self::InvalidScene(message) => write!(f, "场景无效: {message}"),
        }
    }
}

impl std::error::Error for CatalogError {}

/// Everything a render call may ask for: scene builders and theme palettes.
///
/// `Clone` is cheap (`Arc` for builders, small palettes for themes), so the CLI,
/// runtime and web server can each hold their own copy.
#[derive(Clone, Default)]
pub struct Catalog {
    scenes: Vec<(String, SceneBuilder)>,
    themes: Vec<(String, Theme)>,
}

impl fmt::Debug for Catalog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Catalog")
            .field("scenes", &self.scene_names())
            .field("themes", &self.theme_names())
            .finish()
    }
}

impl Catalog {
    /// The five built-in scenes and two built-in themes.
    ///
    /// Built-ins go through the same registration calls as plugins; dedup and id
    /// validation are shared instead of special-cased.
    pub fn builtin() -> Self {
        let mut catalog = Self::default();
        for (id, builder) in [
            (
                "dashboard",
                scenes::dashboard as fn(&Theme) -> Box<dyn Widget>,
            ),
            ("minimal", scenes::minimal),
            ("clock", scenes::clock),
            ("compact", scenes::compact),
            ("dual", scenes::dual),
            ("pixel", crate::scene_pixel::pixel),
        ] {
            catalog
                .register_scene(id, Arc::new(builder))
                .expect("built-in scene ids are unique and valid");
        }
        catalog
            .register_theme("dark", Theme::dark())
            .expect("built-in theme ids are unique and valid");
        catalog
            .register_theme("midnight", Theme::midnight())
            .expect("built-in theme ids are unique and valid");
        catalog
    }

    pub fn register_scene(
        &mut self,
        id: impl Into<String>,
        builder: SceneBuilder,
    ) -> Result<(), CatalogError> {
        let id = id.into();
        validate_id(&id)?;
        if self.has_scene(&id) {
            return Err(CatalogError::Duplicate(id));
        }
        self.scenes.push((id, builder));
        Ok(())
    }

    /// Register a declarative scene spec as a scene. The catalog owns the spec;
    /// the builder closure only borrows it through an `Arc`.
    pub fn register_scene_spec(
        &mut self,
        id: impl Into<String>,
        spec: SceneSpec,
    ) -> Result<(), CatalogError> {
        spec.validate().map_err(CatalogError::InvalidScene)?;
        let spec = Arc::new(spec);
        self.register_scene(id, Arc::new(move |theme| spec.build(theme)))
    }

    pub fn register_theme(
        &mut self,
        id: impl Into<String>,
        theme: Theme,
    ) -> Result<(), CatalogError> {
        let id = id.into();
        validate_id(&id)?;
        if self.has_theme(&id) {
            return Err(CatalogError::Duplicate(id));
        }
        self.themes.push((id, theme));
        Ok(())
    }

    pub fn scene_names(&self) -> Vec<&str> {
        self.scenes.iter().map(|(id, _)| id.as_str()).collect()
    }

    pub fn theme_names(&self) -> Vec<&str> {
        self.themes.iter().map(|(id, _)| id.as_str()).collect()
    }

    pub fn has_scene(&self, id: &str) -> bool {
        self.scenes.iter().any(|(name, _)| name == id)
    }

    pub fn has_theme(&self, id: &str) -> bool {
        self.themes.iter().any(|(name, _)| name == id)
    }

    pub fn theme(&self, id: &str) -> Option<Theme> {
        self.themes
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, theme)| theme.clone())
    }

    pub fn scene(&self, id: &str, theme: &Theme) -> Option<Box<dyn Widget>> {
        self.scenes
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, builder)| builder(theme))
    }

    /// Render `id` at `size` with a resolved theme. `None` for unknown scenes.
    pub fn render(&self, id: &str, size: Size, sample: &Sample, theme: &Theme) -> Option<Canvas> {
        let widget = self.scene(id, theme)?;
        let mut canvas = Canvas::new(size.width, size.height);
        widget.draw(
            &mut canvas,
            crate::geom::Rect::from_size(0, 0, size),
            &crate::layout::Ctx { sample, theme },
        );
        Some(canvas)
    }
}

fn validate_id(id: &str) -> Result<(), CatalogError> {
    let valid = !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'));
    if valid {
        Ok(())
    } else {
        Err(CatalogError::InvalidId(id.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::DemoProvider;

    #[test]
    fn builtins_are_registered_through_the_public_api() {
        let catalog = Catalog::builtin();
        assert_eq!(
            catalog.scene_names(),
            vec!["dashboard", "minimal", "clock", "compact", "dual", "pixel"]
        );
        assert_eq!(catalog.theme_names(), vec!["dark", "midnight"]);
        assert!(catalog.has_scene("clock"));
        assert!(catalog.has_theme("midnight"));
    }

    #[test]
    fn renders_builtin_scenes() {
        let catalog = Catalog::builtin();
        let sample = DemoProvider::new().sample_at(2.0);
        for scene in catalog.scene_names() {
            let canvas = catalog
                .render(scene, Size::square(120), &sample, &Theme::dark())
                .unwrap_or_else(|| panic!("scene {scene} should render"));
            assert!(canvas.encode_png().unwrap().len() > 100);
        }
    }

    #[test]
    fn rejects_duplicate_and_invalid_ids() {
        let mut catalog = Catalog::builtin();
        let builder: SceneBuilder = Arc::new(|theme| scenes::dashboard(theme));
        assert_eq!(
            catalog.register_scene("dashboard", builder.clone()),
            Err(CatalogError::Duplicate("dashboard".into()))
        );
        assert!(matches!(
            catalog.register_scene("bad id", builder.clone()),
            Err(CatalogError::InvalidId(_))
        ));
        assert!(matches!(
            catalog.register_scene("", builder.clone()),
            Err(CatalogError::InvalidId(_))
        ));
        assert_eq!(
            catalog.register_theme("dark", Theme::dark()),
            Err(CatalogError::Duplicate("dark".into()))
        );
    }

    #[test]
    fn registers_a_declarative_scene_spec() {
        use crate::scene_spec::{Metric, SceneSpec, TileSpec};
        let mut catalog = Catalog::builtin();
        let mut spec = SceneSpec::new("ACME STATION");
        spec.tiles = vec![
            TileSpec::new("CPU", Metric::CpuPercent),
            TileSpec::new("TEMP", Metric::CpuTemp),
        ];
        catalog.register_scene_spec("acme.station", spec).unwrap();
        assert!(catalog.has_scene("acme.station"));
        let sample = DemoProvider::new().sample_at(1.0);
        let canvas = catalog
            .render("acme.station", Size::square(240), &sample, &Theme::dark())
            .unwrap();
        assert!(!canvas.encode_png().unwrap().is_empty());

        let mut invalid = SceneSpec::new("BROKEN");
        invalid.tiles.clear();
        assert!(matches!(
            catalog.register_scene_spec("acme.broken", invalid),
            Err(CatalogError::InvalidScene(_))
        ));
    }

    #[test]
    fn accepts_namespaced_plugin_ids() {
        let mut catalog = Catalog::builtin();
        catalog
            .register_theme("acme.synthwave", Theme::dark())
            .unwrap();
        assert!(catalog.has_theme("acme.synthwave"));
        assert!(catalog.has_scene("dashboard"));
        assert!(catalog.theme("missing").is_none());
        assert!(catalog.scene("missing", &Theme::dark()).is_none());
    }
}
