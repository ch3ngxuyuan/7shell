/**
 * 前端 IP 归属地批量查询与增量缓存模块的单元测试。
 * @author Silence
 * @created 2026-12-07
 */
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@/lib/backend/ipGeo", () => ({
  geoLookupBatch: vi.fn(),
  geoRemarkList: vi.fn(async () => ({})),
  geoRemarkSet: vi.fn(async (ip: string, remark: string) => (remark ? { [ip]: remark } : {})),
}));

import { geoLookupBatch, geoRemarkSet } from "@/lib/backend/ipGeo";
import { localIpLabel, resetIpGeoCacheForTest, useIpGeo } from "@/lib/monitor/ipGeo";

describe("useIpGeo", () => {
  beforeEach(() => {
    resetIpGeoCacheForTest();
    vi.mocked(geoLookupBatch).mockReset();
  });

  it("本地直接识别本机与常见内网地址，无需调用后端", () => {
    expect(localIpLabel("127.0.0.1")).toBe("本机");
    expect(localIpLabel("::ffff:127.0.0.1")).toBe("本机");
    expect(localIpLabel("192.168.10.2")).toBe("内网");
    expect(localIpLabel("10.1.2.3")).toBe("内网");
    expect(localIpLabel("172.20.0.5")).toBe("内网");
    expect(localIpLabel("8.8.8.8")).toBeNull();
  });

  it("对公网 IP 去重后批量查询，并缓存结果避免重复 IPC", async () => {
    vi.mocked(geoLookupBatch).mockResolvedValue({
      results: {
        "1.2.3.4": "中国·广东省·深圳市 电信",
        "8.8.8.8": "美国",
      },
      hasXdb: true,
      hasMmdb: true,
      geoipDir: "C:\\geoip",
    });

    const { lookup, locationOf, geoStatus } = useIpGeo();
    await lookup(["127.0.0.1", "1.2.3.4", "1.2.3.4", "8.8.8.8", "192.168.1.1"]);

    expect(geoLookupBatch).toHaveBeenCalledTimes(1);
    expect(geoLookupBatch).toHaveBeenCalledWith(["1.2.3.4", "8.8.8.8"]);
    expect(locationOf("127.0.0.1")).toBe("本机");
    expect(locationOf("192.168.1.1")).toBe("内网");
    expect(locationOf("1.2.3.4")).toBe("中国·广东省·深圳市 电信");
    expect(locationOf("8.8.8.8")).toBe("美国");
    expect(geoStatus.hasXdb).toBe(true);
    expect(geoStatus.hasMmdb).toBe(true);

    // 再次传入已缓存的 IP 不应触发重复 IPC
    await lookup(["1.2.3.4", "8.8.8.8"]);
    expect(geoLookupBatch).toHaveBeenCalledTimes(1);
  });

  it("手动备注归属地优先于内网与离线库结果显示", async () => {
    const { setRemark, locationOf, hasRemark } = useIpGeo();
    await setRemark("192.168.1.1", "公司办公网关");

    expect(geoRemarkSet).toHaveBeenCalledWith("192.168.1.1", "公司办公网关");
    expect(hasRemark("192.168.1.1")).toBe(true);
    expect(locationOf("192.168.1.1")).toBe("内网 [公司办公网关]");
  });

  it("支持 IP 区间与 CIDR 网段备注并在归属地后追加显示", async () => {
    vi.mocked(geoRemarkSet).mockResolvedValue({
      "180.142.71.196-180.142.71.255": "业务出口段",
      "180.142.0.0/16": "大网段兜底",
    });
    const { setRemark, locationOf, remarkOf } = useIpGeo();
    await setRemark("180.142.71.196-180.142.71.255", "业务出口段");
    expect(remarkOf("180.142.71.200")).toBe("业务出口段");
    expect(remarkOf("180.142.10.5")).toBe("大网段兜底");
    expect(locationOf("180.142.71.200")).toContain("[业务出口段]");
  });
});
