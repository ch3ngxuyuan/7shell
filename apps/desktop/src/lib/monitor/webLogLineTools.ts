/**
 * 网站日志行处理工具：
 * - 去除 `grep -n` 历史搜索结果行首自带的源文件行号前缀（如 `1234:` 或 `1234-`）；
 * - 提取单行日志中的首个合法 IP，用于行首展示归属地及批量查询。
 *
 * @author Silence
 * @created 2026-12-08
 */
import { extractIpObservations } from "@/lib/terminal/terminalIpExtractor";

/**
 * 去除 `grep -n` 输出行首自带的源文件行号前缀（命中行 `123:` 或上下文行 `123-`）。
 * 保留组分隔符 `--` 与不含行号前缀的普通行不变。
 * @author Silence
 * @created 2026-12-08
 */
export function stripGrepLineNumberPrefix(line: string): string {
  return line.replace(/^\d+[:-]/, "");
}

/**
 * 提取单行日志中出现的首个合法 IP（兼容 IPv4 与 IPv6，自动跳过 HTTP 引号内的版本号）。
 * @author Silence
 * @created 2026-12-08
 */
export function extractFirstIpFromLogLine(line: string): string {
  if (!line) return "";
  const observations = extractIpObservations(line);
  return observations[0]?.ip ?? "";
}

/**
 * 从一组已提取 IP 的条目中收集去重后的非空 IP 列表，供归属地批量查询使用。
 * @author Silence
 * @created 2026-12-08
 */
export function collectUniqueIps(ips: readonly string[]): string[] {
  const seen = new Set<string>();
  const result: string[] = [];
  for (const ip of ips) {
    if (!ip || seen.has(ip)) continue;
    seen.add(ip);
    result.push(ip);
  }
  return result;
}
