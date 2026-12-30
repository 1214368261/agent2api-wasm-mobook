//! 墨宝网关新版请求签名（`timestamp` / `nonce` / `sign`）。
//!
//! 上游于 2026-12-30 前后把 `api-gateway.shuwenda.com` 下全部接口（含 GET、登录、续期、签到、积分余额）
//! 从旧 MD5 签名切换为新签名：请求头必须带 `timestamp`（毫秒字符串）、`nonce`（UUID v4）、
//! `sign`（对规范化参数串取 SHA-256 后经 base64，再做 RSA-2048 PKCS#1 v1.5 公钥加密的 base64，定长 344 字符）。
//! 旧 MD5 签名返回 `403 请求 nonce 缺失`，完全不签返回 `403 签名参数缺失`。
//!
//! 签名规范化规则（与官方网页 `me` 函数及线上网关实测一致）：
//! - POST/PUT/PATCH 取 JSON 对象顶层字段：字符串原样、null 取空串、其余紧凑 JSON 序列化；
//!   GET 取 query 参数（`+` 先转空格再做百分号解码）；
//! - 参数键值为 `sign`（大小写不敏感）的一律跳过；
//! - 仅当请求头带非空 `authorization` 时，额外加入 `Authorization`（大写 A，值为 trim 后的令牌；
//!   空令牌加入会导致 `403 签名验证失败`）；
//! - 额外加入 `nonce`、`timestamp`；键与值均做 RFC 3986 严格百分号编码，按编码后的 (key, value)
//!   字典序升序排列，以 `key=value` 形式用 `&` 连接。
//!
//! RSA 公钥加密用纯 Rust 大整数模幂实现，不引入新的第三方依赖。

use agent2api_wasm_sdk as sdk;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering};

/// 官方网页内置的 RSA-2048 公钥 PEM（SPKI）提取出的 256 字节大端模数 n，指数固定 e = 65537。
const MODULUS_HEX: &str = concat!(
        "ab2f5541b1477e196090baaf2f8ee5948f8de4acc5174e486fea57905b40fcb7",
        "2c26069c39be776cd42b147928f7d7e78e791729c7585e7c0252d6ae7a7421a2",
        "c6e20d7fa7727a85ace890ec89407a67c9739b8425d8e28bbab8a2ec35035fb8",
        "f26018d62aa3f08e284eb0dac1b5a61e2c4a03b800365b5ec523c9d66947cf8c",
        "b336f981f0a79dec53e117a384a92ca2c6959949383ac8efafe56ed8e79b959b",
        "d626215264fc005e2e6dbca6493a9be0810f439cb09ca2bbcd3922aa22f5f6b1",
        "da94614360e62810f85994fcec68257423b1effbfdbb1818b7a0dc61a212bbc2",
        "c6f469c63c47e4a7c989bf64c5c7026fa052d141d28cb46268ba73160d7aa093"
    );

/// RFC 3986 严格编码（与 JS `encodeURIComponent` 再转义 `!'()*` 一致，空格为 `%20`）。
fn uri_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            other => {
                out.push_str(&format!("%{other:02X}"));
            }
        }
    }
    out
}

/// 解析 query 字符串：按 `&` 分段、按首个 `=` 分键值，把 `+` 视为空格，再做百分号解码。
fn parse_query_pairs(query: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for part in query.split('&') {
        if part.is_empty() {
            continue;
        }
        let (raw_key, raw_val) = match part.split_once('=') {
            Some((k, v)) => (k, v),
            None => (part, ""),
        };
        pairs.push((percent_decode(raw_key), percent_decode(raw_val)));
    }
    pairs
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut idx = 0;
    while idx < bytes.len() {
        match bytes[idx] {
            b'+' => {
                out.push(b' ');
                idx += 1;
            }
            b'%' if idx + 2 < bytes.len() => {
                let hi = hex_val(bytes[idx + 1]);
                let lo = hex_val(bytes[idx + 2]);
                match (hi, lo) {
                    (Some(h), Some(l)) => {
                        out.push((h << 4) | l);
                        idx += 3;
                    }
                    _ => {
                        out.push(bytes[idx]);
                        idx += 1;
                    }
                }
            }
            other => {
                out.push(other);
                idx += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn sign_field_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

fn random_16_bytes() -> [u8; 16] {
    // 优先走宿主提供的 CSPRNG（需 wasm.json 声明 random.v1）。
    if let Ok(raw) = sdk::host("random.bytes", agent2api_wasm_sdk::json!({ "length": 16 })) {
        if let Some(encoded) = raw.as_str() {
            if let Ok(bytes) = STANDARD.decode(encoded) {
                if bytes.len() == 16 {
                    let mut out = [0u8; 16];
                    out.copy_from_slice(&bytes);
                    return out;
                }
            }
        }
    }
    // 兜底（例如本地单测无宿主时）：时间与单调计数器哈希，只用于生成请求 nonce / 填充，不涉及密钥。
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    let now = now_ms();
    let digest = Sha256::digest(format!("mobook-nonce|{now}|{count}").as_bytes());
    let mut out = [0u8; 16];
    out.copy_from_slice(&digest[..16]);
    out
}

fn now_ms() -> i64 {
    let sdk_now = sdk::now();
    if sdk_now > 0 {
        return sdk_now;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(1_700_000_000_000)
}

/// 生成带版本与变体位约束的 UUID v4 字符串。
pub fn uuid_v4() -> String {
    let mut bytes = random_16_bytes();
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{}-{}-{}-{}-{}",
        hex_compact(&bytes[0..4]),
        hex_compact(&bytes[4..6]),
        hex_compact(&bytes[6..8]),
        hex_compact(&bytes[8..10]),
        hex_compact(&bytes[10..16])
    )
}

fn hex_compact(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 拼接待哈希的规范化参数串（供单元测试精确核对）。
pub fn canonical_string(method: &str, query: &str, body: &Value, token: &str, nonce: &str, timestamp: &str) -> String {
    let mut items: Vec<(String, String)> = Vec::new();
    let mut push = |key: &str, val: &str| {
        if !key.eq_ignore_ascii_case("sign") {
            items.push((uri_encode(key), uri_encode(val)));
        }
    };

    match method.to_ascii_uppercase().as_str() {
        "POST" | "PUT" | "PATCH" => {
            if let Some(map) = body.as_object() {
                for (k, v) in map {
                    let text = sign_field_value(v);
                    push(k, &text);
                }
            }
        }
        _ => {
            for (k, v) in parse_query_pairs(query) {
                push(&k, &v);
            }
        }
    }

    let trimmed_token = token.trim();
    if !trimmed_token.is_empty() {
        push("Authorization", trimmed_token);
    }
    push("nonce", nonce);
    push("timestamp", timestamp);

    items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    items
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&")
}

/// 给发往官方网关的请求头统一附上 `timestamp` / `nonce` / `sign`。
///
/// - `method`：HTTP 方法；`query`：URL 中 `?` 后的原始查询串（不含 `?`）。
/// - `body`：POST/PUT/PATCH 的 JSON 对象请求体；GET 传 `Value::Null` 即可。
/// - `token`：账号令牌；空字符串表示不携带 `Authorization`（签名串也不加入该项）。
pub fn apply(headers: &mut Value, method: &str, query: &str, body: &Value, token: &str) {
    let timestamp = now_ms().to_string();
    let nonce = uuid_v4();
    let canonical = canonical_string(method, query, body, token, &nonce, &timestamp);
    let digest = Sha256::digest(canonical.as_bytes());
    let digest_b64 = STANDARD.encode(digest);
    let encrypted = rsa_pkcs1_v15_encrypt(digest_b64.as_bytes());
    let signature = STANDARD.encode(encrypted);

    if let Some(map) = headers.as_object_mut() {
        map.insert("timestamp".to_string(), Value::String(timestamp));
        map.insert("nonce".to_string(), Value::String(nonce));
        map.insert("sign".to_string(), Value::String(signature));
    }
}

const LIMBS: usize = 64;

fn modulus_limbs() -> [u32; LIMBS] {
    let mut bytes = [0u8; 256];
    let hex_bytes = MODULUS_HEX.as_bytes();
    assert_eq!(hex_bytes.len(), 512, "RSA-2048 模数十六进制长度必须为 512");
    for idx in 0..256 {
        bytes[idx] = (hex_val(hex_bytes[idx * 2]).unwrap() << 4) | hex_val(hex_bytes[idx * 2 + 1]).unwrap();
    }
    bytes_to_limbs(&bytes)
}

fn bytes_to_limbs(bytes: &[u8]) -> [u32; LIMBS] {
    assert_eq!(bytes.len(), 256, "输入字节长度必须为 256");
    let mut limbs = [0u32; LIMBS];
    // bytes 为大端；limb[0] 为最低 32 位，共 256/4 = 64 格。
    for (i, chunk) in bytes.rchunks_exact(4).enumerate() {
        limbs[i] = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }
    limbs
}

fn limbs_to_bytes(limbs: &[u32; LIMBS]) -> [u8; 256] {
    let mut out = [0u8; 256];
    for i in 0..LIMBS {
        let b = limbs[i].to_be_bytes();
        let off = 256 - 4 * (i + 1);
        out[off..off + 4].copy_from_slice(&b);
    }
    out
}

fn wide_cmp(a: &[u32; 65], b: &[u32; 65]) -> std::cmp::Ordering {
    for i in (0..65).rev() {
        if a[i] != b[i] {
            return a[i].cmp(&b[i]);
        }
    }
    std::cmp::Ordering::Equal
}

fn wide_sub(a: &mut [u32; 65], b: &[u32; 65]) {
    let mut borrow: u64 = 0;
    for i in 0..65 {
        let lhs = a[i] as u64;
        let rhs = b[i] as u64 + borrow;
        if lhs >= rhs {
            a[i] = (lhs - rhs) as u32;
            borrow = 0;
        } else {
            a[i] = (lhs + (1u64 << 32) - rhs) as u32;
            borrow = 1;
        }
    }
}

fn mul_wide(a: &[u32; LIMBS], b: &[u32; LIMBS]) -> [u64; 129] {
    let mut out = [0u64; 129];
    for i in 0..LIMBS {
        let mut carry: u64 = 0;
        for j in 0..LIMBS {
            let cur = out[i + j] + (a[i] as u64) * (b[j] as u64) + carry;
            out[i + j] = cur & 0xFFFF_FFFF;
            carry = cur >> 32;
        }
        let mut k = i + LIMBS;
        while carry > 0 {
            let cur = out[k] + carry;
            out[k] = cur & 0xFFFF_FFFF;
            carry = cur >> 32;
            k += 1;
        }
    }
    out
}

fn reduce_wide(wide: &[u64; 129], modulus: &[u32; LIMBS]) -> [u32; LIMBS] {
    let mut m65 = [0u32; 65];
    m65[..LIMBS].copy_from_slice(modulus);
    let mut rem = [0u32; 65];
    for bit in (0..4096).rev() {
        let word = bit / 32;
        let offset = bit % 32;
        let bit_val = ((wide[word] >> offset) & 1) as u32;
        let mut carry = bit_val;
        for limb in rem.iter_mut() {
            let next = (*limb >> 31) & 1;
            *limb = (*limb << 1) | carry;
            carry = next;
        }
        if wide_cmp(&rem, &m65) != std::cmp::Ordering::Less {
            wide_sub(&mut rem, &m65);
        }
    }
    let mut out = [0u32; LIMBS];
    out.copy_from_slice(&rem[..LIMBS]);
    out
}

fn modmul(a: &[u32; LIMBS], b: &[u32; LIMBS], modulus: &[u32; LIMBS]) -> [u32; LIMBS] {
    reduce_wide(&mul_wide(a, b), modulus)
}

fn modpow_65537(base: &[u32; LIMBS], modulus: &[u32; LIMBS]) -> [u32; LIMBS] {
    // e = 65537 = 2^16 + 1：自乘 16 次后再乘一次底数。
    let mut result = *base;
    for _ in 0..16 {
        result = modmul(&result, &result, modulus);
    }
    modmul(&result, base, modulus)
}

/// RSA-2048 PKCS#1 v1.5 公钥加密。明文长度须不超过 245 字节（本场景恒为 44 字节 base64 摘要）。
fn rsa_pkcs1_v15_encrypt_with_ps(message: &[u8], ps: &[u8]) -> [u8; 256] {
    assert!(ps.iter().all(|b| *b != 0), "PKCS#1 v1.5 填充字节不能为 0");
    assert_eq!(ps.len(), 256 - message.len() - 3, "PS 长度必须为 256 - mLen - 3");
    // EM = 0x00 || 0x02 || PS || 0x00 || M
    let mut em = [0u8; 256];
    em[0] = 0x00;
    em[1] = 0x02;
    em[2..2 + ps.len()].copy_from_slice(ps);
    em[2 + ps.len()] = 0x00;
    em[3 + ps.len()..].copy_from_slice(message);

    let n = modulus_limbs();
    let base = bytes_to_limbs(&em);
    let out = modpow_65537(&base, &n);
    limbs_to_bytes(&out)
}

fn rsa_pkcs1_v15_encrypt(message: &[u8]) -> [u8; 256] {
    let ps_len = 256 - message.len() - 3;
    let mut ps = Vec::with_capacity(ps_len);
    let mut block = Sha256::digest(message);
    while ps.len() < ps_len {
        for b in block.iter() {
            if *b != 0 && ps.len() < ps_len {
                ps.push(*b);
            }
        }
        if ps.len() < ps_len {
            block = Sha256::digest(&block);
        }
    }
    rsa_pkcs1_v15_encrypt_with_ps(message, &ps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn modulus_matches_expected_hex() {
        let n = modulus_limbs();
        let raw = limbs_to_bytes(&n);
        assert_eq!(hex_compact(&raw).as_str(), MODULUS_HEX);
    }

    #[test]
    fn rsa_pkcs1_encrypt_matches_python_reference_vector() {
        // Python: msg=b"A"*44, PS=b"\x01"*209, pow(em, 65537, N) 的 256 字节 hex。
        let expected = concat!(
        "3faafe27210e51e2ba654eb229778cc83391f2ea909973c9f05c62934e71be68",
        "ae4983f3977332648f2caf2957312c76e1ebe755f3e24167adf79378f8e35661",
        "d52df3aafea32b5433ddfb76dea705f099c2cb8e70ecb2ef37dbdf4fd23cfff1",
        "e6c711caac25c58ca490f5d6cc365e35a5de9ba3698d6104db54ada7ef0fab7b",
        "02db4655b7e6b5fb8712cc276b4a4f296c889fc8afe0fe5703c8b30b8cd7565f",
        "aea30985b46014d10d6fe98b87157fe8a57af8b1e20dbd4743df1da12b67049f",
        "058e7f53aa40d22bc9d45733b59360db8b7d2764887c307cc756abbef4194798",
        "0c4bdf9e247bd5e10fcea9b47d17141e6f5bcb894e2fa2124db616ee8f876a8d"
    );
        let out = rsa_pkcs1_v15_encrypt_with_ps(&[b'A'; 44], &[1u8; 209]);
        assert_eq!(hex_compact(&out).as_str(), expected);
    }

    #[test]
    fn canonical_string_post_encodes_and_sorts_and_includes_auth() {
        let body = json!({
            "_userId": 123,
            "accountType": "10",
            "note": "a b&c",
            "sign": "ignored",
            "nullable": null
        });
        let s = canonical_string("POST", "ignored=1", &body, " tok-1 ", "11111111-2222-4333-8444-555555555555", "1700000000000");
        assert_eq!(
            s,
            "Authorization=tok-1&_userId=123&accountType=10&nonce=11111111-2222-4333-8444-555555555555&note=a%20b%26c&nullable=&timestamp=1700000000000"
        );
    }

    #[test]
    fn canonical_string_get_uses_decoded_query_and_omits_empty_auth() {
        let s = canonical_string("GET", "b=two%20words&a=1+2&sign=drop", &Value::Null, "", "n", "t");
        assert_eq!(s, "a=1%202&b=two%20words&nonce=n&timestamp=t");
    }

    #[test]
    fn uuid_v4_shape_is_valid() {
        let u = uuid_v4();
        assert_eq!(u.len(), 36);
        assert_eq!(u.as_bytes()[14], b'4');
        let v = u.as_bytes()[19];
        assert!(matches!(v, b'8' | b'9' | b'a' | b'b'));
    }
}
