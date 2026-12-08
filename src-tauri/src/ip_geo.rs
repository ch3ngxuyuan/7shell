//! 本地双库离线 IP 归属地批量查询模块（`ip2region.xdb` + `GeoLite2-City.mmdb`）。
//!
//! 独立拆分此文件以最小化对上游代码的侵入，便于后续同步原作者代码时减少合并冲突。
//!
//! 双库互补策略：
//! 1. 回环地址（`127.0.0.0/8`、`::1`）直接返回 `本机`；内网/私有/链路本地地址直接返回 `内网`。
//! 2. IPv4 公网地址优先查 `ip2region.xdb`：
//!    - 命中中国大陆及港澳台时直接采用（带省市与运营商信息，国内最准）；
//!    - 命中海外地址且已加载 `GeoLite2-City.mmdb` 时优先采用 `mmdb`（海外省市与中文地名更准），未命中时回退 `ip2region`。
//! 3. IPv6 公网地址（非 IPv4 映射）直接查 `GeoLite2-City.mmdb`。
//! 4. 支持热加载：将数据库文件放入配置目录的 `geoip/` 子目录（或通过 `SEVENSHELL_GEOIP_DIR` 指定）即可自动识别并加载，无需重启应用。
//!
//! @author Silence
//! @created 2026-12-07

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use encoding_rs::GBK;
use maxminddb::geoip2;
use serde::{Deserialize, Serialize};
use tauri_plugin_dialog::DialogExt as _;

/// 允许通过环境变量覆盖本地 GeoIP 数据库目录。
const GEOIP_DIR_OVERRIDE: &str = "SEVENSHELL_GEOIP_DIR";
/// 手动 IP 归属地备注文件名（存储在配置目录下）。
const IP_REMARKS_FILE: &str = "ip_remarks.json";

/// `ip2region.xdb` 二进制结构常量（v2 规范）。
const XDB_HEADER_LEN: usize = 256;
const XDB_VECTOR_INDEX_SIZE: usize = 8;
const XDB_VECTOR_INDEX_COLS: usize = 256;
const XDB_VECTOR_INDEX_BYTES: usize = XDB_VECTOR_INDEX_COLS * XDB_VECTOR_INDEX_COLS * XDB_VECTOR_INDEX_SIZE;
const XDB_SEGMENT_INDEX_SIZE: usize = 14;

/// 批量归属地查询响应结构，同时携带当前离线库加载状态与存放目录，方便前端展示提示。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeoLookupBatchResult {
    /// 原始 IP 字符串 -> 格式化后的归属地文本（未查到时为空字符串）
    pub results: HashMap<String, String>,
    /// 是否已加载 `ip2region.xdb`
    pub has_xdb: bool,
    /// 是否已加载 `.mmdb`（如 `GeoLite2-City.mmdb`）
    pub has_mmdb: bool,
    /// 是否已加载 QQ 纯真数据库 `qqwry.dat`
    pub has_qqwry: bool,
    /// 推荐存放数据库文件的目录路径（`<config_dir>/geoip`）
    pub geoip_dir: String,
}

/// 纯 Rust 全内存 QQ 纯真 IP 数据库（`qqwry.dat`）查询器。
///
/// 采用标准纯真二进制索引结构：8 字节头（首/末索引偏移）+ 7 字节定长索引表 + 0x01/0x02 重定向记录区，
/// 使用 GBK 解码并自动清洗 `CZ88.NET` 占位符。
/// @author Silence
/// @created 2026-12-07
struct QqwrySearcher {
    buffer: Vec<u8>,
    first_index: usize,
    index_count: usize,
}

impl QqwrySearcher {
    /// 从字节切片构造纯真数据库查询器并校验索引边界。
    /// @author Silence
    /// @created 2026-12-07
    fn from_bytes(buffer: Vec<u8>) -> Option<Self> {
        if buffer.len() < 8 {
            return None;
        }
        let first_index = read_u32_le(&buffer, 0)? as usize;
        let last_index = read_u32_le(&buffer, 4)? as usize;
        if last_index < first_index || last_index + 7 > buffer.len() {
            return None;
        }
        let index_count = (last_index - first_index) / 7 + 1;
        Some(Self {
            buffer,
            first_index,
            index_count,
        })
    }

    /// 按 IPv4 整数执行纯真索引表二分查找，返回格式化后的归属地文本。
    /// @author Silence
    /// @created 2026-12-07
    fn search_v4(&self, ip: Ipv4Addr) -> Option<String> {
        if self.index_count == 0 {
            return None;
        }
        let target = u32::from(ip);
        let mut low = 0usize;
        let mut high = self.index_count - 1;
        let mut matched: Option<usize> = None;

        while low <= high {
            let mid = (low + high) / 2;
            let idx_offset = self.first_index + mid * 7;
            let start_ip = read_u32_le(&self.buffer, idx_offset)?;
            if target < start_ip {
                if mid == 0 {
                    break;
                }
                high = mid - 1;
            } else {
                matched = Some(idx_offset);
                low = mid + 1;
            }
        }

        let idx_offset = matched?;
        let record_offset = read_u24_le(&self.buffer, idx_offset + 4)?;
        let end_ip = read_u32_le(&self.buffer, record_offset)?;
        if target > end_ip {
            return None;
        }

        let (country, area) = self.read_location(record_offset + 4)?;
        format_qqwry_location(&country, &area)
    }

    /// 读取纯真记录区中的国家与地区（ISP）字段，支持模式 1（0x01）与模式 2（0x02）指针重定向。
    /// @author Silence
    /// @created 2026-12-07
    fn read_location(&self, offset: usize) -> Option<(String, String)> {
        let mode = *self.buffer.get(offset)?;
        match mode {
            0x01 => {
                let redirect = read_u24_le(&self.buffer, offset + 1)?;
                let inner_mode = *self.buffer.get(redirect)?;
                if inner_mode == 0x02 {
                    let country_offset = read_u24_le(&self.buffer, redirect + 1)?;
                    let (country, _) = self.read_gbk_cstring(country_offset)?;
                    let area = self.read_area(redirect + 4);
                    Some((country, area))
                } else {
                    let (country, next_offset) = self.read_gbk_cstring(redirect)?;
                    let area = self.read_area(next_offset);
                    Some((country, area))
                }
            }
            0x02 => {
                let country_offset = read_u24_le(&self.buffer, offset + 1)?;
                let (country, _) = self.read_gbk_cstring(country_offset)?;
                let area = self.read_area(offset + 4);
                Some((country, area))
            }
            _ => {
                let (country, next_offset) = self.read_gbk_cstring(offset)?;
                let area = self.read_area(next_offset);
                Some((country, area))
            }
        }
    }

    /// 读取地区（运营商/明细）字段，兼容 0x01/0x02 重定向。
    /// @author Silence
    /// @created 2026-12-07
    fn read_area(&self, offset: usize) -> String {
        let Some(&mode) = self.buffer.get(offset) else {
            return String::new();
        };
        if mode == 0x01 || mode == 0x02 {
            let Some(redirect) = read_u24_le(&self.buffer, offset + 1) else {
                return String::new();
            };
            if redirect == 0 {
                return String::new();
            }
            self.read_gbk_cstring(redirect).map(|(s, _)| s).unwrap_or_default()
        } else {
            self.read_gbk_cstring(offset).map(|(s, _)| s).unwrap_or_default()
        }
    }

    /// 从指定偏移读取以 `\0` 结尾的 GBK 字符串，返回解码后的文本与下一个字节偏移。
    /// @author Silence
    /// @created 2026-12-07
    fn read_gbk_cstring(&self, offset: usize) -> Option<(String, usize)> {
        let slice = self.buffer.get(offset..)?;
        let len = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
        let (decoded, _, _) = GBK.decode(&slice[..len]);
        let next = offset.saturating_add(len).saturating_add(1);
        Some((decoded.into_owned(), next))
    }
}

/// 纯 Rust 全内存 `ip2region.xdb`（v2）查询器，微秒级查询且无第三方解析库依赖。
struct XdbSearcher {
    buffer: Vec<u8>,
}

impl XdbSearcher {
    /// 从字节切片构造查询器并校验最小头部与索引长度。
    /// @author Silence
    /// @created 2026-12-07
    fn from_bytes(buffer: Vec<u8>) -> Option<Self> {
        if buffer.len() < XDB_HEADER_LEN + XDB_VECTOR_INDEX_BYTES {
            return None;
        }
        Some(Self { buffer })
    }

    /// 按 IPv4 整数执行 VectorIndex + SegmentIndex 二分查找。
    /// @author Silence
    /// @created 2026-12-07
    fn search_v4(&self, ip: Ipv4Addr) -> Option<String> {
        let ip_num = u32::from(ip);
        let il0 = ((ip_num >> 24) & 0xFF) as usize;
        let il1 = ((ip_num >> 16) & 0xFF) as usize;
        let vec_offset = XDB_HEADER_LEN + (il0 * XDB_VECTOR_INDEX_COLS + il1) * XDB_VECTOR_INDEX_SIZE;

        let s_ptr = read_u32_le(&self.buffer, vec_offset)? as usize;
        let e_ptr = read_u32_le(&self.buffer, vec_offset + 4)? as usize;
        if s_ptr == 0 || e_ptr < s_ptr || e_ptr + XDB_SEGMENT_INDEX_SIZE > self.buffer.len() {
            return None;
        }

        let mut low = 0usize;
        let mut high = (e_ptr - s_ptr) / XDB_SEGMENT_INDEX_SIZE;

        while low <= high {
            let mid = (low + high) / 2;
            let seg_offset = s_ptr + mid * XDB_SEGMENT_INDEX_SIZE;
            let start_ip = read_u32_le(&self.buffer, seg_offset)?;
            let end_ip = read_u32_le(&self.buffer, seg_offset + 4)?;

            if ip_num < start_ip {
                if mid == 0 {
                    break;
                }
                high = mid - 1;
            } else if ip_num > end_ip {
                low = mid + 1;
            } else {
                let data_len = read_u16_le(&self.buffer, seg_offset + 8)? as usize;
                let data_ptr = read_u32_le(&self.buffer, seg_offset + 10)? as usize;
                let end = data_ptr.checked_add(data_len)?;
                let raw = self.buffer.get(data_ptr..end)?;
                return String::from_utf8(raw.to_vec()).ok();
            }
        }

        None
    }
}

/// 文件指纹，用于检测用户放入或更新数据库文件后自动热重载。
#[derive(Debug, Clone, PartialEq, Eq)]
struct FileStamp {
    path: PathBuf,
    len: u64,
    modified: Option<SystemTime>,
}

impl FileStamp {
    /// 读取指定文件的大小与修改时间指纹，用于判断是否需要热重载。
    /// @author Silence
    /// @created 2026-12-07
    fn of(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        if !meta.is_file() {
            return None;
        }
        Some(Self {
            path: path.to_path_buf(),
            len: meta.len(),
            modified: meta.modified().ok(),
        })
    }
}

/// 离线库内存缓存容器，按需懒加载并在文件变动时热更新（支持 ip2region.xdb + GeoLite2 mmdb + qqwry.dat）。
#[derive(Default)]
struct GeoDatabaseCache {
    xdb_stamp: Option<FileStamp>,
    xdb: Option<XdbSearcher>,
    mmdb_stamp: Option<FileStamp>,
    mmdb: Option<maxminddb::Reader<Vec<u8>>>,
    qqwry_stamp: Option<FileStamp>,
    qqwry: Option<QqwrySearcher>,
    remarks_stamp: Option<FileStamp>,
    remarks: HashMap<String, String>,
}

impl GeoDatabaseCache {
    /// 同步磁盘上的 `.xdb`、`.mmdb` 与 `qqwry.dat` 文件状态，有新增或更新时自动重载。
    /// @author Silence
    /// @created 2026-12-07
    fn refresh(&mut self, search_dirs: &[PathBuf]) {
        let xdb_path = find_first_existing(search_dirs, &["ip2region.xdb", "ip2region_v4.xdb"]);
        let next_xdb_stamp = xdb_path.as_deref().and_then(FileStamp::of);
        if next_xdb_stamp != self.xdb_stamp {
            self.xdb = next_xdb_stamp
                .as_ref()
                .and_then(|stamp| fs::read(&stamp.path).ok())
                .and_then(XdbSearcher::from_bytes);
            self.xdb_stamp = next_xdb_stamp;
        }

        let mmdb_path = find_first_existing(search_dirs, &["GeoLite2-City.mmdb", "GeoLite2-Country.mmdb"]);
        let next_mmdb_stamp = mmdb_path.as_deref().and_then(FileStamp::of);
        if next_mmdb_stamp != self.mmdb_stamp {
            self.mmdb = next_mmdb_stamp
                .as_ref()
                .and_then(|stamp| fs::read(&stamp.path).ok())
                .and_then(|bytes| maxminddb::Reader::from_source(bytes).ok());
            self.mmdb_stamp = next_mmdb_stamp;
        }

        let qqwry_path = find_first_existing(search_dirs, &["qqwry.dat", "QQWry.dat", "qqwry_lastest.dat"]);
        let next_qqwry_stamp = qqwry_path.as_deref().and_then(FileStamp::of);
        if next_qqwry_stamp != self.qqwry_stamp {
            self.qqwry = next_qqwry_stamp
                .as_ref()
                .and_then(|stamp| fs::read(&stamp.path).ok())
                .and_then(QqwrySearcher::from_bytes);
            self.qqwry_stamp = next_qqwry_stamp;
        }

        if let Some(remarks_path) = resolve_remarks_path() {
            let next_remarks_stamp = FileStamp::of(&remarks_path);
            if next_remarks_stamp != self.remarks_stamp {
                self.remarks = next_remarks_stamp
                    .as_ref()
                    .and_then(|stamp| fs::read_to_string(&stamp.path).ok())
                    .and_then(|text| serde_json::from_str::<HashMap<String, String>>(&text).ok())
                    .unwrap_or_default();
                self.remarks_stamp = next_remarks_stamp;
            }
        }
    }

    /// 使用三库互补策略查询单个公网 IP 的归属地（ip2region -> GeoLite2 mmdb -> QQ 纯真 qqwry.dat）。
    /// @author Silence
    /// @created 2026-12-07
    fn lookup_public(&self, ip: IpAddr) -> Option<String> {
        match ip {
            IpAddr::V4(v4) => {
                let xdb_raw = self.xdb.as_ref().and_then(|db| db.search_v4(v4));
                let xdb_formatted = xdb_raw.as_deref().and_then(format_xdb_region);

                // 国内（含港澳台）优先使用 ip2region（省市与运营商更精准）
                if let Some(ref region) = xdb_formatted
                    && is_china_region(region)
                {
                    return Some(region.clone());
                }

                // 海外 IP 优先尝试 MaxMind mmdb，未命中时回退 ip2region，最后回退 QQ 纯真数据库
                if let Some(mmdb_region) = self.lookup_mmdb(IpAddr::V4(v4)) {
                    return Some(mmdb_region);
                }

                if xdb_formatted.is_some() {
                    return xdb_formatted;
                }

                self.qqwry.as_ref().and_then(|db| db.search_v4(v4))
            }
            IpAddr::V6(v6) => self.lookup_mmdb(IpAddr::V6(v6)),
        }
    }

    /// 从 MaxMind `.mmdb` 读取中文优先的「国家·省/州·城市」归属地。
    /// @author Silence
    /// @created 2026-12-07
    fn lookup_mmdb(&self, ip: IpAddr) -> Option<String> {
        let reader = self.mmdb.as_ref()?;
        let city: geoip2::City<'_> = reader.lookup(ip).ok()?;

        let country = city.country.as_ref().and_then(|c| pick_localized_name(c.names.as_ref()));
        let subdivision = city
            .subdivisions
            .as_ref()
            .and_then(|list| list.first())
            .and_then(|sub| pick_localized_name(sub.names.as_ref()));
        let city_name = city.city.as_ref().and_then(|c| pick_localized_name(c.names.as_ref()));

        join_location_parts([country, subdivision, city_name], None)
    }
}

/// 获取全局双库缓存锁实例。
/// @author Silence
/// @created 2026-12-07
fn global_cache() -> &'static Mutex<GeoDatabaseCache> {
    static CACHE: OnceLock<Mutex<GeoDatabaseCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(GeoDatabaseCache::default()))
}

/// Tauri 命令：批量查询一组 IP 的归属地（自动去重、跳过本地/内网直判、双库互补）。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub fn geo_lookup_batch(ips: Vec<String>) -> GeoLookupBatchResult {
    let (primary_dir, search_dirs) = resolve_geoip_dirs();
    let mut cache = global_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cache.refresh(&search_dirs);

    let mut results = HashMap::with_capacity(ips.len());
    for raw in ips {
        if results.contains_key(&raw) {
            continue;
        }
        let location = lookup_one(&cache, &raw).unwrap_or_default();
        results.insert(raw, location);
    }

    GeoLookupBatchResult {
        results,
        has_xdb: cache.xdb.is_some(),
        has_mmdb: cache.mmdb.is_some(),
        has_qqwry: cache.qqwry.is_some(),
        geoip_dir: primary_dir.display().to_string(),
    }
}

#[derive(Deserialize)]
struct PconlineResponse {
    addr: Option<String>,
    pro: Option<String>,
    city: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IpApiResponse {
    status: Option<String>,
    country: Option<String>,
    region_name: Option<String>,
    city: Option<String>,
    isp: Option<String>,
}

#[derive(Deserialize)]
struct IpWhoisResponse {
    success: Option<bool>,
    country: Option<String>,
    region: Option<String>,
    city: Option<String>,
    connection: Option<IpWhoisConnection>,
}

#[derive(Deserialize)]
struct IpWhoisConnection {
    isp: Option<String>,
}

/// Tauri 命令：通过在线接口查询单个公网 IP 的归属地（依次尝试太平洋 IP 库、ip-api 中文接口与 ipwho.is）。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn geo_lookup_online(ip: String) -> Result<String, String> {
    let parsed = parse_normalized_ip(&ip).ok_or_else(|| "无效的 IP 地址".to_owned())?;
    if is_loopback_ip(parsed) {
        return Ok("本机".to_owned());
    }
    if is_private_or_local_ip(parsed) {
        return Ok("内网".to_owned());
    }

    let ip_str = parsed.to_string();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .user_agent("7Shell/1.0")
        .build()
        .map_err(|error| error.to_string())?;

    // 1. 优先尝试太平洋网络接口（IPv4 国内极速、中文省市+运营商）
    if parsed.is_ipv4()
        && let Ok(resp) = client
            .get(format!("http://whois.pconline.com.cn/ipJson.jsp?ip={ip_str}&json=true"))
            .send()
            .await
        && let Ok(bytes) = resp.bytes().await
    {
        let (decoded, _, _) = GBK.decode(&bytes);
        if let Ok(parsed_pc) = serde_json::from_str::<PconlineResponse>(decoded.trim()) {
            let addr = parsed_pc.addr.as_deref().map(str::trim).unwrap_or("");
            if !addr.is_empty() && !addr.contains("未知") {
                return Ok(addr.to_owned());
            }
            if let Some(joined) = join_location_parts(
                [
                    parsed_pc.pro.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                    parsed_pc.city.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                ],
                None,
            ) {
                return Ok(joined);
            }
        }
    }

    // 2. 回退 ip-api.com 中文接口（同时支持 IPv4 / IPv6 与海外地址）
    if let Ok(resp) = client
        .get(format!(
            "http://ip-api.com/json/{ip_str}?lang=zh-CN&fields=status,country,regionName,city,isp"
        ))
        .send()
        .await
        && let Ok(bytes) = resp.bytes().await
        && let Ok(body) = serde_json::from_slice::<IpApiResponse>(&bytes)
        && body.status.as_deref() == Some("success")
        && let Some(joined) = join_location_parts(
            [
                body.country.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                body.region_name.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                body.city.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            ],
            body.isp.as_deref().map(str::trim).filter(|s| !s.is_empty()),
        )
    {
        return Ok(joined);
    }

    // 3. 最终回退 ipwho.is（HTTPS）
    if let Ok(resp) = client.get(format!("https://ipwho.is/{ip_str}")).send().await
        && let Ok(bytes) = resp.bytes().await
        && let Ok(body) = serde_json::from_slice::<IpWhoisResponse>(&bytes)
        && body.success == Some(true)
        && let Some(joined) = join_location_parts(
            [
                body.country.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                body.region.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                body.city.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            ],
            body.connection
                .as_ref()
                .and_then(|c| c.isp.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty()),
        )
    {
        return Ok(joined);
    }

    Err("在线接口未能查询到该 IP 的归属地（请检查网络或稍后重试）".to_owned())
}

/// 单个本地 IP 数据库的查询结果明细。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeoSingleDbResult {
    /// 数据库是否已加载
    pub loaded: bool,
    /// 查询到的归属地结果（未加载或未命中时为空字符串）
    pub result: String,
    /// 原始未格式化数据（如有）
    pub raw: String,
}

/// 本地三个 IP 数据库（ip2region.xdb / GeoLite2 mmdb / QQ 纯真 qqwry.dat）独立查询汇总结果。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeoLocalDetailResult {
    pub ip: String,
    pub ip2region: GeoSingleDbResult,
    pub mmdb: GeoSingleDbResult,
    pub qqwry: GeoSingleDbResult,
    pub geoip_dir: String,
}

/// Tauri 命令：同时查询本地 3 个 IP 数据库（ip2region.xdb / GeoLite2 mmdb / qqwry.dat）并返回各自结果明细。
/// @author Silence
/// @created 2026-12-08
#[tauri::command]
pub fn geo_lookup_all_local(ip: String) -> GeoLocalDetailResult {
    let (primary_dir, search_dirs) = resolve_geoip_dirs();
    let mut cache = global_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cache.refresh(&search_dirs);

    let parsed = parse_normalized_ip(&ip);
    let ip_display = parsed.map(|p| p.to_string()).unwrap_or_else(|| ip.trim().to_owned());

    let (xdb_raw, xdb_fmt) = match parsed {
        Some(IpAddr::V4(v4)) => {
            let raw = cache.xdb.as_ref().and_then(|db| db.search_v4(v4));
            let fmt = raw.as_deref().and_then(format_xdb_region);
            (raw.unwrap_or_default(), fmt.unwrap_or_default())
        }
        _ => (String::new(), String::new()),
    };

    let mmdb_fmt = parsed
        .and_then(|addr| cache.lookup_mmdb(addr))
        .unwrap_or_default();

    let qqwry_fmt = match parsed {
        Some(IpAddr::V4(v4)) => cache
            .qqwry
            .as_ref()
            .and_then(|db| db.search_v4(v4))
            .unwrap_or_default(),
        _ => String::new(),
    };

    GeoLocalDetailResult {
        ip: ip_display,
        ip2region: GeoSingleDbResult {
            loaded: cache.xdb.is_some(),
            result: xdb_fmt,
            raw: xdb_raw,
        },
        mmdb: GeoSingleDbResult {
            loaded: cache.mmdb.is_some(),
            result: mmdb_fmt,
            raw: String::new(),
        },
        qqwry: GeoSingleDbResult {
            loaded: cache.qqwry.is_some(),
            result: qqwry_fmt,
            raw: String::new(),
        },
        geoip_dir: primary_dir.display().to_string(),
    }
}

/// Tauri 命令：使用系统默认浏览器打开指定的外部 HTTP/HTTPS 链接（用于在线 IP 归属地页面查询）。
/// @author Silence
/// @created 2026-12-08
#[tauri::command]
pub fn geo_open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("仅支持打开 http:// 或 https:// 链接".to_owned());
    }
    crate::reveal::open_url(trimmed).map_err(|error| error.to_string())
}

/// Tauri 命令：弹出系统原生「另存为」对话框让用户自选路径导出文本/CSV 文件，返回实际保存路径（取消返回 None）。
/// @author Silence
/// @created 2026-12-08
#[tauri::command]
pub async fn geo_export_text_file(
    app: tauri::AppHandle,
    default_name: String,
    content: String,
) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("导出 IP 提取记录")
        .set_file_name(&default_name)
        .add_filter("CSV 表格文件", &["csv"])
        .add_filter("文本文件", &["txt"])
        .save_file(move |picked| {
            let _ = tx.send(picked);
        });

    let Some(file_path) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let path = file_path
        .into_path()
        .map_err(|error| format!("无法解析保存路径：{error}"))?;
    fs::write(&path, content.as_bytes()).map_err(|error| format!("写入文件失败：{error}"))?;
    Ok(Some(path.display().to_string()))
}

/// Tauri 命令：读取全部手动维护的 IP 归属地备注映射。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub fn geo_remark_list() -> HashMap<String, String> {
    let (_, search_dirs) = resolve_geoip_dirs();
    let mut cache = global_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cache.refresh(&search_dirs);
    cache.remarks.clone()
}

/// Tauri 命令：新增、修改或清除指定 IP 的手动归属地备注（空字符串表示删除备注）。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub fn geo_remark_set(ip: String, remark: String) -> Result<HashMap<String, String>, String> {
    let key = normalize_remark_key(&ip).ok_or_else(|| "无效的 IP 地址".to_owned())?;
    let trimmed = remark.trim().to_owned();

    let (_, search_dirs) = resolve_geoip_dirs();
    let mut cache = global_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cache.refresh(&search_dirs);

    if trimmed.is_empty() {
        cache.remarks.remove(&key);
    } else {
        cache.remarks.insert(key, trimmed);
    }

    if let Some(path) = resolve_remarks_path() {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let payload = serde_json::to_string_pretty(&cache.remarks).map_err(|error| error.to_string())?;
        fs::write(&path, payload).map_err(|error| error.to_string())?;
        cache.remarks_stamp = FileStamp::of(&path);
    }

    Ok(cache.remarks.clone())
}

/// 查询单个原始 IP 字符串的基础归属地（方括号、IPv4 映射地址与本机/内网直判；手动备注由前端统一追加在归属地后显示）。
/// @author Silence
/// @created 2026-12-07
fn lookup_one(cache: &GeoDatabaseCache, raw: &str) -> Option<String> {
    let ip = parse_normalized_ip(raw)?;

    if is_loopback_ip(ip) {
        return Some("本机".to_owned());
    }
    if is_private_or_local_ip(ip) {
        return Some("内网".to_owned());
    }

    cache.lookup_public(ip)
}

/// 规范化手动备注字典的键名：支持单个 IP、IPv4 范围（如 `180.142.71.196-180.142.71.255`）与 CIDR 网段（如 `180.142.71.1/16`）。
/// @author Silence
/// @created 2026-12-07
fn normalize_remark_key(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(ip) = parse_normalized_ip(trimmed) {
        return Some(ip.to_string());
    }
    // 支持 IPv4 区间格式：start-end
    if let Some((start_raw, end_raw)) = trimmed.split_once('-') {
        let start_v4: Ipv4Addr = start_raw.trim().parse().ok()?;
        let end_v4: Ipv4Addr = end_raw.trim().parse().ok()?;
        if u32::from(start_v4) <= u32::from(end_v4) {
            return Some(format!("{start_v4}-{end_v4}"));
        }
        return None;
    }
    // 支持 CIDR 网段格式：ip/prefix
    if let Some((ip_raw, prefix_raw)) = trimmed.split_once('/') {
        let ip = parse_normalized_ip(ip_raw)?;
        let prefix: u8 = prefix_raw.trim().parse().ok()?;
        let valid = match ip {
            IpAddr::V4(_) => prefix <= 32,
            IpAddr::V6(_) => prefix <= 128,
        };
        if valid {
            return Some(format!("{ip}/{prefix}"));
        }
        return None;
    }
    None
}

/// 解析手动备注 JSON 文件路径（位于配置目录下）。
/// @author Silence
/// @created 2026-12-07
fn resolve_remarks_path() -> Option<PathBuf> {
    sevenshell_platform::paths::config_dir().map(|dir| dir.join(IP_REMARKS_FILE))
}

/// 解析并规范化 IP（去除首尾空格、`[]` 包裹，以及将 `::ffff:a.b.c.d` 还原为 IPv4）。
/// @author Silence
/// @created 2026-12-07
fn parse_normalized_ip(raw: &str) -> Option<IpAddr> {
    let trimmed = raw.trim().trim_start_matches('[').trim_end_matches(']');
    // 兼容带作用域 ID 的 IPv6 链路本地地址（如 fe80::1%eth0）
    let without_zone = trimmed.split('%').next().unwrap_or(trimmed);
    let parsed: IpAddr = without_zone.parse().ok()?;
    Some(match parsed {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6(v6),
        },
        IpAddr::V4(v4) => IpAddr::V4(v4),
    })
}

/// 判断是否为本机回环 IP 地址。
/// @author Silence
/// @created 2026-12-07
fn is_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => v6.is_loopback(),
    }
}

/// 判断是否为私有地址、CGNAT（100.64.0.0/10）、链路本地或未指定地址。
/// @author Silence
/// @created 2026-12-07
fn is_private_or_local_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || (a == 100 && (64..=127).contains(&b))
        }
        IpAddr::V6(v6) => is_local_v6(v6),
    }
}

/// 判断 IPv6 地址是否属于本地/内网/组播范围。
/// @author Silence
/// @created 2026-12-07
fn is_local_v6(v6: Ipv6Addr) -> bool {
    let first = v6.segments()[0];
    v6.is_unspecified()
        || v6.is_multicast()
        // 唯一本地地址 fc00::/7
        || (first & 0xfe00) == 0xfc00
        // 链路本地地址 fe80::/10
        || (first & 0xffc0) == 0xfe80
}

/// 将 `ip2region` 的 `国家|区域|省份|城市|ISP` 格式化为紧凑易读的展示文本。
/// @author Silence
/// @created 2026-12-07
fn format_xdb_region(raw: &str) -> Option<String> {
    let parts: Vec<&str> = raw.split('|').map(str::trim).collect();
    if parts.is_empty() {
        return None;
    }

    let country = parts.first().copied().filter(|s| !is_empty_xdb_field(s));
    let province = parts.get(2).copied().filter(|s| !is_empty_xdb_field(s));
    let city = parts.get(3).copied().filter(|s| !is_empty_xdb_field(s));
    let isp = parts.get(4).copied().filter(|s| !is_empty_xdb_field(s));

    join_location_parts([country, province, city], isp)
}

/// 判断 `ip2region` 单节字段是否为空占位值。
/// @author Silence
/// @created 2026-12-07
fn is_empty_xdb_field(field: &str) -> bool {
    field.is_empty() || field == "0"
}

/// 判断格式化后的归属地是否属于中国大陆及港澳台地区。
/// @author Silence
/// @created 2026-12-07
fn is_china_region(region: &str) -> bool {
    region.starts_with("中国")
        || region.starts_with("香港")
        || region.starts_with("澳门")
        || region.starts_with("台湾")
}

/// 优先提取简体中文地名，其次通用中文，最后回退英文。
/// @author Silence
/// @created 2026-12-07
fn pick_localized_name<'a>(names: Option<&'a BTreeMap<&'a str, &'a str>>) -> Option<&'a str> {
    let map = names?;
    map.get("zh-CN")
        .or_else(|| map.get("zh"))
        .or_else(|| map.get("en"))
        .copied()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// 将地理层级用 `·` 拼接并去重相邻重复项，若存在运营商则以空格附在末尾。
/// @author Silence
/// @created 2026-12-07
fn join_location_parts<const N: usize>(parts: [Option<&str>; N], isp: Option<&str>) -> Option<String> {
    let mut geo: Vec<&str> = Vec::with_capacity(N);
    for part in parts.into_iter().flatten() {
        if geo.last().copied() != Some(part) {
            geo.push(part);
        }
    }

    if geo.is_empty() {
        return isp.map(str::to_owned);
    }

    let joined = geo.join("·");
    match isp {
        Some(provider) if !provider.is_empty() => Some(format!("{joined} {provider}")),
        _ => Some(joined),
    }
}

/// 解析 GeoIP 数据库搜索目录：
/// 1. 环境变量 `SEVENSHELL_GEOIP_DIR`（最高优先级）
/// 2. 软件可执行文件所在目录：`<exe_dir>/geoip` 与 `<exe_dir>`（方便绿色便携部署，直接放在软件目录下即可生效）
/// 3. 应用配置目录：`<config_dir>/geoip` 与 `<config_dir>`（兼容默认 AppData 配置目录）
/// @author Silence
/// @created 2026-12-07
fn resolve_geoip_dirs() -> (PathBuf, Vec<PathBuf>) {
    let mut dirs = Vec::new();
    if let Some(override_dir) = std::env::var_os(GEOIP_DIR_OVERRIDE) {
        let path = PathBuf::from(override_dir);
        if !path.as_os_str().is_empty() {
            dirs.push(path);
        }
    }

    if let Ok(exe_path) = std::env::current_exe()
        && let Some(exe_dir) = exe_path.parent()
    {
        dirs.push(exe_dir.join("geoip"));
        dirs.push(exe_dir.to_path_buf());
    }

    if let Some(config_dir) = sevenshell_platform::paths::config_dir() {
        dirs.push(config_dir.join("geoip"));
        dirs.push(config_dir);
    }

    let primary = dirs.first().cloned().unwrap_or_else(|| PathBuf::from("geoip"));
    (primary, dirs)
}

/// 在候选目录中按优先级查找第一个存在的数据库文件。
/// @author Silence
/// @created 2026-12-07
fn find_first_existing(dirs: &[PathBuf], filenames: &[&str]) -> Option<PathBuf> {
    for dir in dirs {
        for name in filenames {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// 从字节切片指定偏移处按小端序读取 u32。
/// @author Silence
/// @created 2026-12-07
fn read_u32_le(buffer: &[u8], offset: usize) -> Option<u32> {
    let bytes: [u8; 4] = buffer.get(offset..offset + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

/// 清洗并拼接 QQ 纯真数据库返回的国家与地区字段（剔除 `CZ88.NET` 占位符）。
/// @author Silence
/// @created 2026-12-07
fn format_qqwry_location(country: &str, area: &str) -> Option<String> {
    let clean = |s: &str| -> Option<String> {
        let trimmed = s.replace("CZ88.NET", "").trim().to_owned();
        if trimmed.is_empty() || trimmed == "未知" {
            None
        } else {
            Some(trimmed)
        }
    };
    let c = clean(country);
    let a = clean(area);
    match (c, a) {
        (Some(c), Some(a)) if c != a => Some(format!("{c} {a}")),
        (Some(c), _) => Some(c),
        (None, Some(a)) => Some(a),
        (None, None) => None,
    }
}

/// 从字节切片指定偏移处按小端序读取 24 位无符号整数（纯真数据库专用偏移指针）。
/// @author Silence
/// @created 2026-12-07
fn read_u24_le(buffer: &[u8], offset: usize) -> Option<usize> {
    let b0 = *buffer.get(offset)? as usize;
    let b1 = *buffer.get(offset + 1)? as usize;
    let b2 = *buffer.get(offset + 2)? as usize;
    Some(b0 | (b1 << 8) | (b2 << 16))
}

/// 从字节切片指定偏移处按小端序读取 u16。
/// @author Silence
/// @created 2026-12-07
fn read_u16_le(buffer: &[u8], offset: usize) -> Option<u16> {
    let bytes: [u8; 2] = buffer.get(offset..offset + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造一个最小合法的 `ip2region.xdb`（v2）字节流，包含一条 `1.2.3.0 - 1.2.3.255` 记录。
    /// @author Silence
    /// @created 2026-12-07
    fn build_minimal_xdb(region: &str) -> Vec<u8> {
        let region_bytes = region.as_bytes();
        let data_ptr = XDB_HEADER_LEN + XDB_VECTOR_INDEX_BYTES;
        let seg_ptr = data_ptr + region_bytes.len();
        let mut buf = vec![0u8; seg_ptr + XDB_SEGMENT_INDEX_SIZE];

        // 写入地区数据
        buf[data_ptr..data_ptr + region_bytes.len()].copy_from_slice(region_bytes);

        // 写入 1.2.3.0 - 1.2.3.255 的 SegmentIndex（14 字节）
        let start_ip = u32::from(Ipv4Addr::new(1, 2, 3, 0));
        let end_ip = u32::from(Ipv4Addr::new(1, 2, 3, 255));
        buf[seg_ptr..seg_ptr + 4].copy_from_slice(&start_ip.to_le_bytes());
        buf[seg_ptr + 4..seg_ptr + 8].copy_from_slice(&end_ip.to_le_bytes());
        buf[seg_ptr + 8..seg_ptr + 10].copy_from_slice(&(region_bytes.len() as u16).to_le_bytes());
        buf[seg_ptr + 10..seg_ptr + 14].copy_from_slice(&(data_ptr as u32).to_le_bytes());

        // 写入 VectorIndex 中 (1, 2) 槽位的起止指针
        let vec_offset = XDB_HEADER_LEN + (1 * XDB_VECTOR_INDEX_COLS + 2) * XDB_VECTOR_INDEX_SIZE;
        buf[vec_offset..vec_offset + 4].copy_from_slice(&(seg_ptr as u32).to_le_bytes());
        buf[vec_offset + 4..vec_offset + 8].copy_from_slice(&(seg_ptr as u32).to_le_bytes());

        buf
    }

    #[test]
    fn recognizes_loopback_and_private_addresses_without_databases() {
        let cache = GeoDatabaseCache::default();

        assert_eq!(lookup_one(&cache, "127.0.0.1").as_deref(), Some("本机"));
        assert_eq!(lookup_one(&cache, "::ffff:127.0.0.1").as_deref(), Some("本机"));
        assert_eq!(lookup_one(&cache, "::1").as_deref(), Some("本机"));
        assert_eq!(lookup_one(&cache, "192.168.1.10").as_deref(), Some("内网"));
        assert_eq!(lookup_one(&cache, "10.0.0.5").as_deref(), Some("内网"));
        assert_eq!(lookup_one(&cache, "100.64.1.2").as_deref(), Some("内网"));
        assert_eq!(lookup_one(&cache, "fe80::1%eth0").as_deref(), Some("内网"));
    }

    #[test]
    fn parses_and_formats_xdb_region_entries() {
        let xdb = XdbSearcher::from_bytes(build_minimal_xdb("中国|0|广东省|深圳市|电信")).expect("valid xdb");
        let cache = GeoDatabaseCache {
            xdb: Some(xdb),
            ..Default::default()
        };

        assert_eq!(lookup_one(&cache, "1.2.3.45").as_deref(), Some("中国·广东省·深圳市 电信"));
        assert_eq!(lookup_one(&cache, "::ffff:1.2.3.45").as_deref(), Some("中国·广东省·深圳市 电信"));
        assert_eq!(lookup_one(&cache, "8.8.8.8"), None);
    }

    #[test]
    fn deduplicates_repeated_region_segments() {
        assert_eq!(
            format_xdb_region("中国|0|香港|香港|电讯盈科").as_deref(),
            Some("中国·香港 电讯盈科")
        );
        assert_eq!(format_xdb_region("美国|0|0|0|Cloudflare").as_deref(), Some("美国 Cloudflare"));
    }

    #[test]
    fn normalizes_single_ip_range_and_cidr_remark_keys() {
        assert_eq!(normalize_remark_key("1.2.3.45").as_deref(), Some("1.2.3.45"));
        assert_eq!(normalize_remark_key("::ffff:1.2.3.45").as_deref(), Some("1.2.3.45"));
        assert_eq!(
            normalize_remark_key("180.142.71.196-180.142.71.255").as_deref(),
            Some("180.142.71.196-180.142.71.255")
        );
        assert_eq!(normalize_remark_key("180.142.71.1/16").as_deref(), Some("180.142.71.1/16"));
        assert_eq!(normalize_remark_key("180.142.71.255-180.142.71.1"), None);
        assert_eq!(normalize_remark_key("180.142.71.1/33"), None);
    }

    /// 构造一个最小合法的 QQ 纯真数据库字节流（包含 `8.8.8.0 - 8.8.8.255` 记录）。
    /// @author Silence
    /// @created 2026-12-07
    fn build_minimal_qqwry(country: &str, area: &str) -> Vec<u8> {
        let mut buf = vec![0u8; 8];
        let record_offset = buf.len();
        let end_ip = u32::from(Ipv4Addr::new(8, 8, 8, 255));
        buf.extend_from_slice(&end_ip.to_le_bytes());
        let (c_bytes, _, _) = GBK.encode(country);
        buf.extend_from_slice(&c_bytes);
        buf.push(0);
        let (a_bytes, _, _) = GBK.encode(area);
        buf.extend_from_slice(&a_bytes);
        buf.push(0);

        let index_offset = buf.len();
        let start_ip = u32::from(Ipv4Addr::new(8, 8, 8, 0));
        buf.extend_from_slice(&start_ip.to_le_bytes());
        buf.push((record_offset & 0xFF) as u8);
        buf.push(((record_offset >> 8) & 0xFF) as u8);
        buf.push(((record_offset >> 16) & 0xFF) as u8);

        buf[0..4].copy_from_slice(&(index_offset as u32).to_le_bytes());
        buf[4..8].copy_from_slice(&(index_offset as u32).to_le_bytes());
        buf
    }

    #[test]
    fn falls_back_to_qqwry_when_primary_databases_miss() {
        let qqwry = QqwrySearcher::from_bytes(build_minimal_qqwry("美国", "Google DNS CZ88.NET")).expect("valid qqwry");
        let cache = GeoDatabaseCache {
            qqwry: Some(qqwry),
            ..Default::default()
        };

        assert_eq!(lookup_one(&cache, "8.8.8.8").as_deref(), Some("美国 Google DNS"));
        assert_eq!(lookup_one(&cache, "1.1.1.1"), None);
    }
}
