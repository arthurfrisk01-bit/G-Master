//! 共享参数解析：只识别 `--flag value` 与布尔开关，不引入 clap。

pub(crate) fn flag(rest: &[String], name: &str) -> Option<String> {
    rest.iter()
        .position(|a| a == name)
        .and_then(|i| rest.get(i + 1))
        .cloned()
}

pub(crate) fn has(rest: &[String], name: &str) -> bool {
    rest.iter().any(|a| a == name)
}

/// 只看位置参数：跳过 `--flag` 以及 `--config` 后面跟的路径。
pub(crate) fn positionals(rest: &[String]) -> Vec<&str> {
    let mut out = Vec::new();
    let mut index = 0;
    while index < rest.len() {
        let arg = rest[index].as_str();
        if arg == "--config" {
            index += 2;
            continue;
        }
        if arg.starts_with('-') {
            index += 1;
            continue;
        }
        out.push(arg);
        index += 1;
    }
    out
}
