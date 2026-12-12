//! 启动器版本与项目地址等元信息。

pub struct AppInfo;

impl AppInfo {
    pub const VERSION: &'static str = concat!("v", env!("CARGO_PKG_VERSION"));
    pub const REPOSITORY: &'static str = "https://github.com/xlhmamc/SMCL";
}
