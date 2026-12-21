use serde::{Deserialize, Serialize};

use crate::util::validate_version;

pub const STATE_SCHEMA_VERSION: u32 = 1;
pub const API_VERSION: u32 = 1;

/// 市场只接受这三类资源。`provider` 在宿主清单里存在，但还没有公开契约，
/// 第一版市场不处理。
pub const KINDS: [&str; 3] = ["theme", "scene", "driver"];

/// 资源包可声明的平台。`any` 只适用于纯数据包；驱动必须选具体平台。
pub const PLATFORMS: [&str; 7] = [
    "any",
    "windows-x64",
    "windows-arm64",
    "linux-x64",
    "linux-arm64",
    "macos-x64",
    "macos-arm64",
];

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Theme,
    Scene,
    Driver,
}

impl Kind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "theme" => Some(Self::Theme),
            "scene" => Some(Self::Scene),
            "driver" => Some(Self::Driver),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Theme => "theme",
            Self::Scene => "scene",
            Self::Driver => "driver",
        }
    }

    pub fn from_plugin(kind: gm_plugin::PluginKind) -> Option<Self> {
        match kind {
            gm_plugin::PluginKind::Theme => Some(Self::Theme),
            gm_plugin::PluginKind::Scene => Some(Self::Scene),
            gm_plugin::PluginKind::Driver => Some(Self::Driver),
            gm_plugin::PluginKind::Provider => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SubmissionStatus {
    Pending,
    Approved,
    Rejected,
    Withdrawn,
}

impl SubmissionStatus {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "approved" => Some(Self::Approved),
            "rejected" => Some(Self::Rejected),
            "withdrawn" => Some(Self::Withdrawn),
            _ => None,
        }
    }
}

pub fn valid_platforms(platforms: &[String]) -> bool {
    !platforms.is_empty()
        && platforms
            .iter()
            .all(|platform| PLATFORMS.contains(&platform.as_str()))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Publisher {
    pub id: u64,
    pub name: String,
    /// SHA-256(token) 的十六进制；明文令牌只在创建时返回一次。
    pub token_hash: String,
    /// 展示用的前缀，不参与认证。
    pub token_prefix: String,
    pub disabled: bool,
    pub created_at_ms: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Submission {
    pub id: String,
    pub publisher_id: u64,
    pub kind: Kind,
    pub plugin_id: String,
    pub version: String,
    pub name: String,
    pub description: String,
    pub api_version: u32,
    pub platforms: Vec<String>,
    pub source_url: Option<String>,
    pub license: Option<String>,
    pub changelog: Option<String>,
    pub sha256: String,
    pub package_size: u64,
    pub preview_key: Option<String>,
    /// `png` / `jpeg` / `webp`；与 preview_key 同时出现。
    pub preview_kind: Option<String>,
    pub status: SubmissionStatus,
    pub status_note: Option<String>,
    pub submitted_at_ms: i64,
    pub reviewed_at_ms: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Release {
    pub kind: Kind,
    pub plugin_id: String,
    pub version: String,
    pub submission_id: String,
    pub publisher_id: u64,
    pub name: String,
    pub description: String,
    pub api_version: u32,
    pub platforms: Vec<String>,
    pub source_url: Option<String>,
    pub license: Option<String>,
    pub changelog: Option<String>,
    pub sha256: String,
    pub package_size: u64,
    pub preview_key: Option<String>,
    pub preview_kind: Option<String>,
    pub published_at_ms: i64,
    pub yanked: bool,
    pub yanked_reason: Option<String>,
}

impl Release {
    pub fn version_key(&self) -> (u32, u32, u32) {
        validate_version(&self.version).unwrap_or((0, 0, 0))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub schema_version: u32,
    pub next_publisher_id: u64,
    pub publishers: Vec<Publisher>,
    pub submissions: Vec<Submission>,
    pub releases: Vec<Release>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            schema_version: STATE_SCHEMA_VERSION,
            next_publisher_id: 1,
            publishers: Vec::new(),
            submissions: Vec::new(),
            releases: Vec::new(),
        }
    }
}

impl State {
    pub fn publisher(&self, id: u64) -> Option<&Publisher> {
        self.publishers.iter().find(|publisher| publisher.id == id)
    }

    pub fn publisher_by_token_hash(&self, token_hash: &str) -> Option<&Publisher> {
        self.publishers
            .iter()
            .find(|publisher| publisher.token_hash == token_hash)
    }

    pub fn publisher_name(&self, id: u64) -> &str {
        self.publisher(id)
            .map(|publisher| publisher.name.as_str())
            .unwrap_or("未知发布者")
    }

    pub fn submission(&self, id: &str) -> Option<&Submission> {
        self.submissions.iter().find(|submission| submission.id == id)
    }

    /// 同 kind/id/version 只要还在待审或已通过，就不允许再次投稿。
    pub fn blocking_submission(
        &self,
        kind: Kind,
        plugin_id: &str,
        version: &str,
    ) -> Option<&Submission> {
        self.submissions.iter().find(|submission| {
            submission.kind == kind
                && submission.plugin_id == plugin_id
                && submission.version == version
                && matches!(
                    submission.status,
                    SubmissionStatus::Pending | SubmissionStatus::Approved
                )
        })
    }

    /// 插件 id 在用户机器上对应一个安装目录，因此同一个 id 只能属于一种
    /// 资源类型。待审、已发布（包括已撤回版本）都占用这个 id；被拒绝或
    /// 撤回的投稿不占用。
    pub fn id_used_by_other_kind(&self, kind: Kind, plugin_id: &str) -> bool {
        self.releases
            .iter()
            .any(|release| release.plugin_id == plugin_id && release.kind != kind)
            || self.submissions.iter().any(|submission| {
                submission.plugin_id == plugin_id
                    && submission.kind != kind
                    && matches!(
                        submission.status,
                        SubmissionStatus::Pending | SubmissionStatus::Approved
                    )
            })
    }

    pub fn release(&self, kind: Kind, plugin_id: &str, version: &str) -> Option<&Release> {
        self.releases.iter().find(|release| {
            release.kind == kind
                && release.plugin_id == plugin_id
                && release.version == version
        })
    }

    /// 最新版本按 x.y.z 比较，忽略已撤回的版本。若没有可用版本则返回 None。
    pub fn latest_release(&self, kind: Kind, plugin_id: &str) -> Option<&Release> {
        self.releases
            .iter()
            .filter(|release| {
                release.kind == kind && release.plugin_id == plugin_id && !release.yanked
            })
            .max_by_key(|release| release.version_key())
    }

    /// 每个 (kind, id) 的最新可用版本。
    pub fn latest_releases(&self) -> Vec<&Release> {
        let mut latest: std::collections::BTreeMap<(Kind, &str), &Release> =
            std::collections::BTreeMap::new();
        for release in self.releases.iter().filter(|release| !release.yanked) {
            let key = (release.kind, release.plugin_id.as_str());
            match latest.get(&key) {
                Some(existing) if existing.version_key() >= release.version_key() => {}
                _ => {
                    latest.insert(key, release);
                }
            }
        }
        latest.into_values().collect()
    }

    /// 一个资源的所有可用版本，新版本在前。
    pub fn release_versions(&self, kind: Kind, plugin_id: &str) -> Vec<&Release> {
        let mut versions: Vec<&Release> = self
            .releases
            .iter()
            .filter(|release| {
                release.kind == kind && release.plugin_id == plugin_id && !release.yanked
            })
            .collect();
        versions.sort_by_key(|release| std::cmp::Reverse(release.version_key()));
        versions
    }

    pub fn submission_referenced_by_release(&self, submission_id: &str) -> bool {
        self.releases
            .iter()
            .any(|release| release.submission_id == submission_id)
    }

    pub fn package_referenced(&self, sha256: &str) -> bool {
        self.submissions.iter().any(|submission| {
            submission.sha256 == sha256
                && matches!(
                    submission.status,
                    SubmissionStatus::Pending | SubmissionStatus::Approved
                )
        }) || self
            .releases
            .iter()
            .any(|release| release.sha256 == sha256)
    }

    pub fn preview_referenced(&self, preview_key: &str) -> bool {
        self.submissions.iter().any(|submission| {
            submission.preview_key.as_deref() == Some(preview_key)
                && matches!(
                    submission.status,
                    SubmissionStatus::Pending | SubmissionStatus::Approved
                )
        }) || self
            .releases
            .iter()
            .any(|release| release.preview_key.as_deref() == Some(preview_key))
    }
}
