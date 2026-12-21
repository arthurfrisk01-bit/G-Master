//! G-Master 社区市场公共服务器。
//!
//! 服务只做三件事：提供已发布插件的目录与下载、接收发布者投稿、让管理员
//! 审核。它不会执行、加载或渲染任何投稿内容；插件由客户端在用户机器上
//! 安装和执行。
//!
//! 设计约束：
//!
//! 1. 包按内容寻址（SHA-256）落盘，元数据用单个 JSON 状态文件持久化；
//!    第一版只支持单实例部署，API 不暴露存储实现。
//! 2. 投稿在上传时就完成结构校验：清单、路径、符号链接、解压体积、驱动
//!    可执行文件是否存在、预览图是否真的是图片。校验失败不进待审队列。
//! 3. 发布者用一次性显示的令牌认证；服务端只保存令牌哈希。审核使用独立
//!    的管理员令牌。
//! 4. 公开目录只包含管理员已通过的版本；被撤回（yank）的版本不出现在目录、
//!    最新版本和下载接口里。

pub mod api;
pub mod archive;
pub mod auth;
pub mod config;
pub mod error;
pub mod model;
pub mod store;
pub mod util;
pub mod web;

pub use api::{router, AppState};
pub use config::Config;
pub use error::ApiError;
pub use model::Kind;
