use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, RwLock};

use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::ApiError;
use crate::model::{State, STATE_SCHEMA_VERSION};

/// 单实例的内容寻址存储 + JSON 状态文件。
///
/// 包和预览图按 SHA-256 命名，写入后不再修改；状态文件用「写临时文件 +
/// rename」原子替换。所有状态修改都在一把写锁里完成，读请求拿快照。
pub struct Market {
    data_dir: PathBuf,
    state: RwLock<State>,
    /// 串行化“写内容文件 + 提交状态”和“清理未引用文件”，避免清理与新投稿
    /// 写同一内容时互相踩踏。管理员更新状态不持这把锁。
    mutation_lock: Mutex<()>,
}

impl Market {
    pub fn open(data_dir: impl Into<PathBuf>) -> Result<Self, String> {
        let data_dir = data_dir.into();
        fs::create_dir_all(&data_dir)
            .map_err(|error| format!("无法创建数据目录 {}: {error}", data_dir.display()))?;
        for sub in ["packages", "previews", "tmp"] {
            let path = data_dir.join(sub);
            fs::create_dir_all(&path)
                .map_err(|error| format!("无法创建目录 {}: {error}", path.display()))?;
        }

        let state_path = data_dir.join("state.json");
        let state = if state_path.exists() {
            let bytes = fs::read(&state_path)
                .map_err(|error| format!("无法读取 {}: {error}", state_path.display()))?;
            let state: State = serde_json::from_slice(&bytes)
                .map_err(|error| format!("{} 不是有效的状态文件: {error}", state_path.display()))?;
            if state.schema_version != STATE_SCHEMA_VERSION {
                return Err(format!(
                    "{} 的 schema_version 为 {}，本版本支持 {}",
                    state_path.display(),
                    state.schema_version,
                    STATE_SCHEMA_VERSION
                ));
            }
            state
        } else {
            State::default()
        };

        Ok(Self {
            data_dir,
            state: RwLock::new(state),
            mutation_lock: Mutex::new(()),
        })
    }

    pub fn lock_mutation(&self) -> MutexGuard<'_, ()> {
        self.mutation_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn snapshot(&self) -> State {
        self.state
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// 在克隆上修改，持久化成功后才替换内存状态；失败时内存状态不变。
    pub fn update<T>(
        &self,
        mutate: impl FnOnce(&mut State) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let mut guard = self
            .state
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut next = guard.clone();
        let result = mutate(&mut next)?;
        self.persist(&next).map_err(ApiError::internal)?;
        *guard = next;
        Ok(result)
    }

    fn persist(&self, state: &State) -> Result<(), String> {
        let bytes = serde_json::to_vec(state)
            .map_err(|error| format!("无法序列化状态文件: {error}"))?;
        self.write_atomic(&self.data_dir.join("state.json"), &bytes)
    }

    pub fn packages_dir(&self) -> PathBuf {
        self.data_dir.join("packages")
    }

    pub fn previews_dir(&self) -> PathBuf {
        self.data_dir.join("previews")
    }

    pub fn package_path(&self, sha256: &str) -> PathBuf {
        self.packages_dir().join(format!("{sha256}.zip"))
    }

    pub fn preview_path(&self, preview_key: &str) -> PathBuf {
        self.previews_dir().join(preview_key)
    }

    /// 写入内容寻址的插件包，返回 (sha256, 字节数)。
    pub fn store_package(&self, bytes: &[u8]) -> Result<(String, u64), ApiError> {
        let digest = Sha256::digest(bytes);
        let sha256 = hex::encode(digest);
        let path = self.package_path(&sha256);
        if !path.exists() {
            self.write_atomic(&path, bytes)
                .map_err(ApiError::internal)?;
        }
        Ok((sha256, bytes.len() as u64))
    }

    pub fn store_preview(&self, bytes: &[u8]) -> Result<String, ApiError> {
        let digest = Sha256::digest(bytes);
        let key = hex::encode(digest);
        let path = self.preview_path(&key);
        if !path.exists() {
            self.write_atomic(&path, bytes)
                .map_err(ApiError::internal)?;
        }
        Ok(key)
    }

    /// 在状态更新提交后清理不再被任何投稿/发布引用的内容。若同内容仍被
    /// 其他投稿或已撤回版本引用则保留。
    pub fn cleanup_if_unreferenced(&self, sha256: &str, preview_key: Option<&str>) {
        let _mutation = self.lock_mutation();
        let state = self
            .state
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if !state.package_referenced(sha256) {
            let path = self.package_path(sha256);
            if let Err(error) = fs::remove_file(&path) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    eprintln!("[gm-market] 无法清理包 {}: {error}", path.display());
                }
            }
        }
        if let Some(preview_key) = preview_key {
            if !state.preview_referenced(preview_key) {
                let path = self.preview_path(preview_key);
                if let Err(error) = fs::remove_file(&path) {
                    if error.kind() != std::io::ErrorKind::NotFound {
                        eprintln!("[gm-market] 无法清理预览图 {}: {error}", path.display());
                    }
                }
            }
        }
    }

    fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        let tmp = self
            .data_dir
            .join("tmp")
            .join(format!("{}.tmp", Uuid::new_v4().simple()));
        let result = (|| -> std::io::Result<()> {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, path)?;
            if let Ok(dir) = fs::File::open(path.parent().unwrap_or(&self.data_dir)) {
                let _ = dir.sync_all();
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result.map_err(|error| format!("无法写入 {}: {error}", path.display()))
    }
}
