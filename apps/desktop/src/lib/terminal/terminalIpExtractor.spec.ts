/**
 * 终端实时 IP 提取器的单元测试：验证 ANSI 剥离、IPv4/IPv6 识别、内网判定以及 Nginx/Apache 日志解析。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { describe, expect, it } from "vitest";

import {
  extractIpObservations,
  isPrivateOrLoopbackIp,
  isValidIpv4,
  stripAnsi,
} from "@/lib/terminal/terminalIpExtractor";

describe("terminalIpExtractor", () => {
  it("strips ANSI color sequences cleanly", () => {
    const raw = "\x1b[32m119.130.58.103\x1b[0m - - [07/Dec/2026:02:30:15 +0800]\r";
    expect(stripAnsi(raw)).toBe("119.130.58.103 - - [07/Dec/2026:02:30:15 +0800]");
  });

  it("validates IPv4 and distinguishes private/loopback addresses", () => {
    expect(isValidIpv4("119.130.58.103")).toBe(true);
    expect(isValidIpv4("999.1.2.3")).toBe(false);
    expect(isValidIpv4("01.2.3.4")).toBe(false);
    expect(isPrivateOrLoopbackIp("127.0.0.1")).toBe(true);
    expect(isPrivateOrLoopbackIp("192.168.1.10")).toBe(true);
    expect(isPrivateOrLoopbackIp("10.0.0.8")).toBe(true);
    expect(isPrivateOrLoopbackIp("172.20.1.5")).toBe(true);
    expect(isPrivateOrLoopbackIp("::1")).toBe(true);
    expect(isPrivateOrLoopbackIp("119.130.58.103")).toBe(false);
  });

  it("extracts IP, HTTP method, path, status and User-Agent from access log lines", () => {
    const line =
      '124.65.110.230 - - [07/Dec/2026:02:45:10 +0800] "POST /api/v1/login HTTP/1.1" 401 128 "-" "Mozilla/5.0 Chrome/131.0"';
    const items = extractIpObservations(line);
    expect(items).toHaveLength(1);
    expect(items[0]).toMatchObject({
      ip: "124.65.110.230",
      isPrivate: false,
      method: "POST",
      path: "/api/v1/login",
      status: "401",
      userAgent: "Mozilla/5.0 Chrome/131.0",
    });
  });

  it("does not treat HH:MM:SS timestamps as IPv6 addresses", () => {
    const line = "2026-12-07 02:45:10 INFO connected from 14.112.131.17 port 54400";
    const items = extractIpObservations(line);
    expect(items.map((x) => x.ip)).toEqual(["14.112.131.17"]);
  });

  it("ignores browser version strings like Chrome/158.0.0.0 inside User-Agent", () => {
    const line =
      '183.13.124.206 - - [07/Dec/2026:11:44:37 +0800] "GET /wms.php HTTP/1.1" 200 148 "https://erp.example.com" "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/158.0.0.0 Safari/537.36"';
    const items = extractIpObservations(line);
    expect(items.map((x) => x.ip)).toEqual(["183.13.124.206"]);
  });
});
