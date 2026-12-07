//! 兼容旧版 `procps-ng`（如 CentOS 7 的 3.3.10）的 `ps` 进程采集命令构造模块。
//!
//! 独立拆分此文件以最小化对上游 `monitor.rs` 的侵入，便于后续同步原作者代码时减少合并冲突。
//!
//! @author Silence
//! @created 2026-12-07

/// 将逗号分隔的 `ps -o` 列定义（如 `"pid=,user=,pcpu=,pmem=,rss=,comm=,args="`）
/// 转换为多个独立的 `-o` 参数，避免在 CentOS 7 (`procps-ng 3.3.10`) 等严格按 POSIX 规则
/// 解析 `-o col=header` 的系统上，第一个 `=` 将后续逗号及列名整体吞并成第一列表头。
///
/// @author Silence
/// @created 2026-12-07
pub(crate) fn ps_busiest_command(columns: &str, rows: usize) -> String {
    let format_args = columns
        .split(',')
        .map(str::trim)
        .filter(|column| !column.is_empty())
        .map(|column| format!("-o {column}"))
        .collect::<Vec<_>>()
        .join(" ");

    format!("ps -e {format_args} 2>/dev/null | sort -k3 -nr | head -n {rows}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_ps_columns_into_separate_output_flags() {
        let command = ps_busiest_command("pid=,user=,pcpu=,pmem=,rss=,comm=,args=", 20);

        assert_eq!(
            command,
            "ps -e -o pid= -o user= -o pcpu= -o pmem= -o rss= -o comm= -o args= 2>/dev/null | sort -k3 -nr | head -n 20"
        );
    }

    #[test]
    fn ignores_empty_segments_and_surrounding_spaces() {
        let command = ps_busiest_command(" pid= , user= ,, comm= ", 100);

        assert_eq!(
            command,
            "ps -e -o pid= -o user= -o comm= 2>/dev/null | sort -k3 -nr | head -n 100"
        );
    }
}
