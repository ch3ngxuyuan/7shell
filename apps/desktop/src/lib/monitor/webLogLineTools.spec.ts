import { describe, expect, it } from "vitest";

import { collectUniqueIps, extractFirstIpFromLogLine, stripGrepLineNumberPrefix } from "@/lib/monitor/webLogLineTools";

describe("webLogLineTools", () => {
  it("去除 grep -n 命中行与上下文行的源文件行号前缀，并保留分隔符与普通行", () => {
    expect(
      stripGrepLineNumberPrefix('12345:113.66.33.22 - - [08/Dec/2026:12:00:01 +0800] "GET / HTTP/1.1" 200 100'),
    ).toBe('113.66.33.22 - - [08/Dec/2026:12:00:01 +0800] "GET / HTTP/1.1" 200 100');

    expect(
      stripGrepLineNumberPrefix('12344-113.66.33.22 - - [08/Dec/2026:12:00:00 +0800] "GET /a HTTP/1.1" 200 50'),
    ).toBe('113.66.33.22 - - [08/Dec/2026:12:00:00 +0800] "GET /a HTTP/1.1" 200 50');

    expect(stripGrepLineNumberPrefix("--")).toBe("--");
    expect(stripGrepLineNumberPrefix("plain log without line number")).toBe("plain log without line number");
  });

  it("提取单行日志中的首个合法 IP 并忽略 UA 版本号", () => {
    expect(
      extractFirstIpFromLogLine(
        '113.66.33.22 - - [08/Dec/2026:12:00:01 +0800] "GET /api HTTP/1.1" 200 512 "-" "Mozilla/5.0 Chrome/131.0.0.0"',
      ),
    ).toBe("113.66.33.22");

    expect(extractFirstIpFromLogLine('9999:8.8.8.8 "GET /health HTTP/1.1" 200 2')).toBe("8.8.8.8");
    expect(extractFirstIpFromLogLine("--")).toBe("");
    expect(extractFirstIpFromLogLine("")).toBe("");
  });

  it("去重收集非空 IP 列表", () => {
    expect(collectUniqueIps(["1.1.1.1", "", "8.8.8.8", "1.1.1.1"])).toEqual(["1.1.1.1", "8.8.8.8"]);
  });
});
