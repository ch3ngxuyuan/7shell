/**
 * 进程页与网络页过滤纯函数的单元测试。
 * @author Silence
 * @created 2026-12-07
 */
import { describe, expect, it } from "vitest";

import {
  collectConnectionStates,
  collectProtocols,
  createConnectionFilter,
  createListenerFilter,
  createProcessFilter,
  filterConnections,
  filterListeners,
  filterProcesses,
  isLocalhostAddress,
  sortConnections,
} from "@/lib/monitor/inspectFilters";
import type { ProcessRow } from "@/lib/monitor/processes";
import type { ListenerRow } from "@/lib/monitor/sockets";
import type { SocketRow } from "@/types/monitor";

/**
 * 构造测试用进程行。
 * @author Silence
 * @created 2026-12-07
 */
function processRow(overrides: Partial<ProcessRow["sample"]>): ProcessRow {
  return {
    cpuPercent: 1.0,
    sample: {
      pid: 100,
      user: "root",
      name: "nginx",
      command: "nginx: master process /usr/sbin/nginx",
      executable: "/usr/sbin/nginx",
      cpuPercent: 1.0,
      memoryPercent: 0.5,
      residentBytes: 1024,
      cpuTicks: 100,
      ...overrides,
    },
  };
}

/**
 * 构造测试用监听行。
 * @author Silence
 * @created 2026-12-07
 */
function listenerRow(overrides: Partial<SocketRow>): ListenerRow {
  return {
    socket: {
      protocol: "tcp",
      state: "LISTEN",
      address: "0.0.0.0",
      port: 80,
      pid: 100,
      process: "nginx",
      peerAddress: "",
      peerPort: 0,
      sentBytes: null,
      receivedBytes: null,
      ...overrides,
    },
    summary: { connections: 0, peers: 0, sentBytes: null, receivedBytes: null },
  };
}

/**
 * 构造测试用连接行。
 * @author Silence
 * @created 2026-12-07
 */
function connectionRow(overrides: Partial<SocketRow>): SocketRow {
  return {
    protocol: "tcp",
    state: "ESTAB",
    address: "10.0.0.5",
    port: 443,
    pid: 100,
    process: "nginx",
    peerAddress: "203.0.113.10",
    peerPort: 54321,
    sentBytes: 100,
    receivedBytes: 200,
    ...overrides,
  };
}

describe("filterProcesses", () => {
  const rows = [
    processRow({ pid: 1, user: "root", name: "sshd", command: "/usr/sbin/sshd -D" }),
    processRow({ pid: 2, user: "www-data", name: "nginx", command: "nginx: worker process" }),
    processRow({ pid: 3, user: "mysql", name: "mysqld", command: "/usr/sbin/mysqld --daemonize" }),
  ];

  it("按用户名、进程名称、命令行分别过滤且不区分大小写", () => {
    expect(filterProcesses(rows, { ...createProcessFilter(), user: "WWW" }).map((r) => r.sample.pid)).toEqual([2]);
    expect(filterProcesses(rows, { ...createProcessFilter(), name: "SQL" }).map((r) => r.sample.pid)).toEqual([3]);
    expect(filterProcesses(rows, { ...createProcessFilter(), command: "worker" }).map((r) => r.sample.pid)).toEqual([
      2,
    ]);
  });

  it("多条件同时填写时取交集", () => {
    const matched = filterProcesses(rows, { user: "root", name: "ssh", command: "-D" });
    expect(matched.map((r) => r.sample.pid)).toEqual([1]);

    const empty = filterProcesses(rows, { user: "root", name: "nginx", command: "" });
    expect(empty).toEqual([]);
  });
});

describe("filterListeners", () => {
  const rows = [
    listenerRow({ pid: 1, process: "sshd", port: 22, protocol: "tcp" }),
    listenerRow({ pid: 2, process: "nginx", port: 80, protocol: "tcp6" }),
    listenerRow({ pid: 3, process: "dnsmasq", port: 53, protocol: "udp" }),
  ];

  it("支持按名称、端口、协议组合过滤并提取协议选项", () => {
    expect(collectProtocols(rows)).toEqual(["tcp", "tcp6", "udp"]);
    expect(filterListeners(rows, { ...createListenerFilter(), name: "ngi" }).map((r) => r.socket.port)).toEqual([80]);
    expect(filterListeners(rows, { ...createListenerFilter(), port: "53" }).map((r) => r.socket.process)).toEqual([
      "dnsmasq",
    ]);
    expect(filterListeners(rows, { ...createListenerFilter(), protocol: "tcp" }).map((r) => r.socket.port)).toEqual([
      22,
    ]);
  });
});

describe("filterConnections", () => {
  const rows = [
    connectionRow({ peerAddress: "127.0.0.1", peerPort: 40001, state: "ESTAB" }),
    connectionRow({ peerAddress: "::ffff:127.0.0.1", peerPort: 40002, state: "TIME-WAIT" }),
    connectionRow({ peerAddress: "::1", peerPort: 40003, state: "ESTAB" }),
    connectionRow({ peerAddress: "198.51.100.25", peerPort: 51000, state: "ESTAB" }),
    connectionRow({ peerAddress: "198.51.100.88", peerPort: 52000, state: "CLOSE-WAIT" }),
  ];

  it("正确识别本机回环地址并在启用排除开关时过滤掉", () => {
    expect(isLocalhostAddress("127.0.0.1")).toBe(true);
    expect(isLocalhostAddress("::ffff:127.0.0.1")).toBe(true);
    expect(isLocalhostAddress("::1")).toBe(true);
    expect(isLocalhostAddress("198.51.100.25")).toBe(false);

    const excluded = filterConnections(rows, { ...createConnectionFilter(), excludeLocalhost: true });
    expect(excluded.map((r) => r.peerAddress)).toEqual(["198.51.100.25", "198.51.100.88"]);
  });

  it("支持按 IP、端口、状态组合过滤并提取状态选项", () => {
    expect(collectConnectionStates(rows)).toEqual(["CLOSE-WAIT", "ESTAB", "TIME-WAIT"]);

    const matched = filterConnections(
      rows,
      {
        ip: "198.51.100",
        location: "广东",
        port: "520",
        excludeLocalhost: true,
        state: "CLOSE-WAIT",
      },
      (ip) => (ip === "198.51.100.88" ? "中国·广东省·深圳市 电信" : "中国·北京市 联通"),
    );
    expect(matched.map((r) => r.peerAddress)).toEqual(["198.51.100.88"]);
  });

  it("支持按对端 IP 数值与接收流量排序，且空流量始终排末尾", () => {
    const sample = [
      connectionRow({ peerAddress: "10.0.0.10", receivedBytes: 2048 }),
      connectionRow({ peerAddress: "10.0.0.2", receivedBytes: null }),
      connectionRow({ peerAddress: "10.0.0.1", receivedBytes: 8192 }),
    ];

    expect(sortConnections(sample, "peer", false).map((r) => r.peerAddress)).toEqual([
      "10.0.0.1",
      "10.0.0.2",
      "10.0.0.10",
    ]);
    expect(sortConnections(sample, "peer", true).map((r) => r.peerAddress)).toEqual([
      "10.0.0.10",
      "10.0.0.2",
      "10.0.0.1",
    ]);
    expect(sortConnections(sample, "received", true).map((r) => r.peerAddress)).toEqual([
      "10.0.0.1",
      "10.0.0.10",
      "10.0.0.2",
    ]);
    expect(sortConnections(sample, "received", false).map((r) => r.peerAddress)).toEqual([
      "10.0.0.10",
      "10.0.0.1",
      "10.0.0.2",
    ]);
  });
});
