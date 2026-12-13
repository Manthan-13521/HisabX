//! Cloudflare R2 S3-Compatible API Client using AWS Signature V4 (`region = "auto"`, `service = "s3"`).
//!
//! Security & Free-Tier Guardrails:
//!   - Private buckets; credentials read strictly from OS credential store (`SecretStore`).
//!   - Path-style endpoints restricted to isolated business prefix:
//!       `hisab/businesses/<business_id>/backups/<backup_id>.hisab.enc`
//!   - Supports single-shot `PutObject` (<= 8 MiB) and Multipart Upload (> 8 MiB) with clean abort on error.
//!   - Verifies uploaded `Content-Length` & `x-amz-meta-hisab-*` metadata via `HeadObject` before rotation.

use crate::cloud::secrets::{SecretStore, SECRET_R2_ACCESS_KEY_ID, SECRET_R2_SECRET_ACCESS_KEY};
use crate::cloud::{sort_remote_backups_desc, CloudRemoteBackup};
use crate::error::{AppError, AppResult};
use chrono::Utc;
use hmac::{Hmac, Mac};
use quick_xml::events::Event;
use quick_xml::Reader;
use reqwest::blocking::{Client, RequestBuilder};
use reqwest::StatusCode;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use url::Url;

type HmacSha256 = Hmac<Sha256>;

const MULTIPART_THRESHOLD_BYTES: usize = 8 * 1024 * 1024;
const MULTIPART_CHUNK_BYTES: usize = 5 * 1024 * 1024;
pub const R2_FREE_TIER_STORAGE_BYTES: u64 = 10 * 1024 * 1024 * 1024; // 10 GB-month standard free allowance

#[derive(Debug, Clone)]
pub struct R2Config {
    pub account_id: String,
    pub bucket_name: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    pub endpoint_override: String,
}

impl R2Config {
    pub fn resolve_endpoint(&self) -> AppResult<Url> {
        let ov = self.endpoint_override.trim().trim_end_matches('/');
        let base = if ov.is_empty() {
            let acc = self.account_id.trim();
            if acc.is_empty() {
                return Err(AppError::Validation(
                    "Cloudflare Account ID is required".into(),
                ));
            }
            format!("https://{acc}.r2.cloudflarestorage.com")
        } else {
            ov.to_string()
        };
        let parsed = Url::parse(&base)
            .map_err(|e| AppError::Validation(format!("Invalid Cloudflare R2 endpoint URL: {e}")))?;
        crate::cloud::ensure_isolated_cloud_url_allowed(parsed.as_str(), "Cloudflare R2")?;
        Ok(parsed)
    }

    pub fn load_from_secrets(
        secrets: &dyn SecretStore,
        account_id: &str,
        bucket_name: &str,
        endpoint_override: &str,
    ) -> AppResult<Self> {
        let access_key_id = secrets
            .get_secret(SECRET_R2_ACCESS_KEY_ID)?
            .unwrap_or_default();
        let secret_access_key = secrets
            .get_secret(SECRET_R2_SECRET_ACCESS_KEY)?
            .unwrap_or_default();
        if account_id.trim().is_empty()
            || bucket_name.trim().is_empty()
            || access_key_id.trim().is_empty()
            || secret_access_key.trim().is_empty()
        {
            return Err(AppError::Validation(
                "Cloudflare R2 credentials or bucket settings are incomplete".into(),
            ));
        }
        Ok(Self {
            account_id: account_id.trim().to_string(),
            bucket_name: bucket_name.trim().to_string(),
            access_key_id,
            secret_access_key,
            endpoint_override: endpoint_override.trim().to_string(),
        })
    }
}

pub fn business_backup_prefix(business_id: &str) -> String {
    let safe_biz: String = business_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    format!("hisab/businesses/{safe_biz}/backups/")
}

pub fn all_hisab_prefix() -> &'static str {
    "hisab/businesses/"
}

pub fn backup_object_key(business_id: &str, backup_id: &str) -> String {
    format!("{}{}.hisab.enc", business_backup_prefix(business_id), backup_id)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex::encode(h.finalize())
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn aws_percent_encode(input: &str, encode_slash: bool) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.as_bytes() {
        let ch = *b as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~') || (!encode_slash && ch == '/') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn host_header_value(url: &Url) -> String {
    match (url.host_str(), url.port()) {
        (Some(h), Some(p)) => format!("{h}:{p}"),
        (Some(h), None) => h.to_string(),
        _ => String::new(),
    }
}

fn http_client() -> AppResult<Client> {
    Client::builder()
        .redirect(crate::cloud::cloud_redirect_policy("Cloudflare R2"))
        .connect_timeout(std::time::Duration::from_secs(30))
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| AppError::Storage(format!("HTTP client initialization failed: {e}")))
}

fn transfer_http_client() -> AppResult<Client> {
    Client::builder()
        .redirect(crate::cloud::cloud_redirect_policy("Cloudflare R2"))
        .connect_timeout(std::time::Duration::from_secs(30))
        .timeout(std::time::Duration::from_secs(1800))
        .build()
        .map_err(|e| AppError::Storage(format!("HTTP transfer client initialization failed: {e}")))
}

fn read_chunk_exact_or_eof(file: &mut File, buf: &mut [u8]) -> AppResult<usize> {
    let mut total = 0usize;
    while total < buf.len() {
        let n = file.read(&mut buf[total..])?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(total)
}

fn signed_r2_request(
    client: &Client,
    cfg: &R2Config,
    method: &str,
    path_in_endpoint: &str,
    query: &BTreeMap<String, String>,
    extra_headers: &BTreeMap<String, String>,
    payload: &[u8],
) -> AppResult<RequestBuilder> {
    let base = cfg.resolve_endpoint()?;
    let now = Utc::now();
    let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
    let date_stamp = now.format("%Y%m%d").to_string();
    let region = "auto";
    let service = "s3";

    let canonical_uri = aws_percent_encode(path_in_endpoint, false);
    let canonical_querystring: String = query
        .iter()
        .map(|(k, v)| format!("{}={}", aws_percent_encode(k, true), aws_percent_encode(v, true)))
        .collect::<Vec<_>>()
        .join("&");

    let payload_hash = sha256_hex(payload);

    let mut headers_to_sign = BTreeMap::new();
    headers_to_sign.insert("host".to_string(), host_header_value(&base));
    headers_to_sign.insert("x-amz-content-sha256".to_string(), payload_hash.clone());
    headers_to_sign.insert("x-amz-date".to_string(), amz_date.clone());
    for (k, v) in extra_headers {
        headers_to_sign.insert(k.to_ascii_lowercase(), v.trim().to_string());
    }

    let canonical_headers: String = headers_to_sign
        .iter()
        .map(|(k, v)| format!("{k}:{v}\n"))
        .collect();
    let signed_headers: String = headers_to_sign
        .keys()
        .cloned()
        .collect::<Vec<_>>()
        .join(";");

    let canonical_request = format!(
        "{method}\n{canonical_uri}\n{canonical_querystring}\n{canonical_headers}\n{signed_headers}\n{payload_hash}"
    );
    let credential_scope = format!("{date_stamp}/{region}/{service}/aws4_request");
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{credential_scope}\n{}",
        sha256_hex(canonical_request.as_bytes())
    );

    let k_date = hmac_sha256(format!("AWS4{}", cfg.secret_access_key).as_bytes(), date_stamp.as_bytes());
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, service.as_bytes());
    let k_signing = hmac_sha256(&k_service, b"aws4_request");
    let signature = hex::encode(hmac_sha256(&k_signing, string_to_sign.as_bytes()));

    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={}/{}, SignedHeaders={}, Signature={}",
        cfg.access_key_id.trim(),
        credential_scope,
        signed_headers,
        signature
    );

    let full_url = if canonical_querystring.is_empty() {
        format!("{}{}", base.as_str().trim_end_matches('/'), canonical_uri)
    } else {
        format!(
            "{}{}?{}",
            base.as_str().trim_end_matches('/'),
            canonical_uri,
            canonical_querystring
        )
    };

    let req_method = reqwest::Method::from_bytes(method.as_bytes())
        .map_err(|e| AppError::Internal(e.to_string()))?;
    let mut builder = client
        .request(req_method, &full_url)
        .header("x-amz-date", amz_date)
        .header("x-amz-content-sha256", payload_hash)
        .header("Authorization", authorization);

    for (k, v) in extra_headers {
        builder = builder.header(k.as_str(), v.as_str());
    }
    if !payload.is_empty() {
        builder = builder.body(payload.to_vec());
    }
    Ok(builder)
}

fn map_r2_error(status: StatusCode, body: &str) -> AppError {
    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        let lower = body.to_lowercase();
        if lower.contains("invalidaccesskeyid")
            || lower.contains("signaturedoesnotmatch")
            || lower.contains("expired")
            || status == StatusCode::UNAUTHORIZED
        {
            return AppError::Expired(format!(
                "Cloudflare R2 credentials rejected or expired ({status})"
            ));
        }
        return AppError::Storage(format!(
            "Cloudflare R2 access denied ({status}) — check bucket permissions"
        ));
    }
    if status.as_u16() == 507 || body.to_lowercase().contains("quota") {
        return AppError::Storage(
            "Cloudflare R2 storage limit reached — existing backups preserved".into(),
        );
    }
    AppError::Storage(format!("Cloudflare R2 API error {status}: {body}"))
}

/// Tests Cloudflare R2 connectivity & read/write/delete bucket permissions safely
/// via a zero-object `ListObjectsV2` followed by a temporary healthcheck probe object.
pub fn test_connection(cfg: &R2Config) -> AppResult<()> {
    let client = http_client()?;
    let path = format!("/{}", cfg.bucket_name.trim());
    let mut query = BTreeMap::new();
    query.insert("list-type".into(), "2".into());
    query.insert("max-keys".into(), "1".into());
    query.insert("prefix".into(), all_hisab_prefix().into());
    let resp = signed_r2_request(&client, cfg, "GET", &path, &query, &BTreeMap::new(), &[])?
        .send()
        .map_err(|e| AppError::Storage(format!("Could not reach Cloudflare R2: {e}")))?;
    if !resp.status().is_success() {
        let s = resp.status();
        let b = resp.text().unwrap_or_default();
        return Err(map_r2_error(s, &b));
    }

    let probe_key = format!("hisab/.hisab-write-probe-{}", uuid::Uuid::new_v4());
    let probe_path = format!("/{}/{}", cfg.bucket_name.trim(), probe_key);
    let mut put_headers = BTreeMap::new();
    put_headers.insert("content-type".into(), "application/octet-stream".into());
    let put_resp = signed_r2_request(
        &client,
        cfg,
        "PUT",
        &probe_path,
        &BTreeMap::new(),
        &put_headers,
        b"hisab-probe",
    )?
    .send()
    .map_err(|e| AppError::Storage(format!("Could not verify Cloudflare R2 write access: {e}")))?;
    if !put_resp.status().is_success() {
        let s = put_resp.status();
        let b = put_resp.text().unwrap_or_default();
        return Err(map_r2_error(s, &b));
    }

    let del_resp = signed_r2_request(
        &client,
        cfg,
        "DELETE",
        &probe_path,
        &BTreeMap::new(),
        &BTreeMap::new(),
        &[],
    )?
    .send()
    .map_err(|e| AppError::Storage(format!("Could not verify Cloudflare R2 delete access: {e}")))?;
    if !del_resp.status().is_success() && del_resp.status() != StatusCode::NOT_FOUND {
        let s = del_resp.status();
        let b = del_resp.text().unwrap_or_default();
        return Err(map_r2_error(s, &b));
    }
    Ok(())
}

#[derive(Debug, Default)]
struct ParsedObjectEntry {
    key: String,
    size: u64,
    last_modified: String,
}

fn r2_xml_error(error: impl std::fmt::Display) -> AppError {
    AppError::Storage(format!("Invalid XML response from Cloudflare R2: {error}"))
}

fn read_r2_scalar(reader: &mut Reader<&[u8]>, element: &str) -> AppResult<String> {
    let mut value = String::new();
    loop {
        match reader.read_event().map_err(r2_xml_error)? {
            Event::Text(text) => value.push_str(text.as_ref()),
            Event::CData(text) => value.push_str(text.as_ref()),
            Event::GeneralRef(reference) => {
                if let Some(character) = reference.resolve_char_ref().map_err(r2_xml_error)? {
                    value.push(character);
                } else {
                    let text = quick_xml::escape::resolve_xml_entity(reference.as_ref())
                        .ok_or_else(|| r2_xml_error("unsupported entity reference"))?;
                    value.push_str(text);
                }
            }
            Event::Comment(_) => {}
            Event::End(end) if end.name().as_ref() == element => return Ok(value),
            _ => return Err(r2_xml_error(format!("expected text in {element}"))),
        }
    }
}

fn parse_list_objects_xml(xml: &str) -> AppResult<(Vec<ParsedObjectEntry>, Option<String>)> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    let mut current: Option<ParsedObjectEntry> = None;
    let mut truncated = false;
    let mut next = None;
    loop {
        match reader.read_event().map_err(r2_xml_error)? {
            Event::Start(start) => {
                let name = start.name();
                let name = name.as_ref();
                if let Some(item) = current.as_mut() {
                    match name {
                        "Key" => item.key = read_r2_scalar(&mut reader, "Key")?,
                        "Size" => {
                            let size = read_r2_scalar(&mut reader, "Size")?;
                            item.size = size.trim().parse().map_err(r2_xml_error)?;
                        }
                        "LastModified" => {
                            item.last_modified = read_r2_scalar(&mut reader, "LastModified")?.trim().into();
                        }
                        _ => {
                            reader.read_to_end(start.name()).map_err(r2_xml_error)?;
                        }
                    }
                } else {
                    match name {
                        "Contents" => current = Some(ParsedObjectEntry::default()),
                        "IsTruncated" => {
                            truncated = read_r2_scalar(&mut reader, "IsTruncated")?
                                .trim().parse().map_err(r2_xml_error)?;
                        }
                        "NextContinuationToken" => next = Some(read_r2_scalar(&mut reader, "NextContinuationToken")?),
                        _ => {}
                    }
                }
            }
            Event::End(end) if end.name().as_ref() == "Contents" => {
                if let Some(item) = current.take().filter(|item| !item.key.is_empty()) {
                    out.push(item);
                }
            }
            Event::End(end) if end.name().as_ref() == "ListBucketResult" => {
                let token = if truncated {
                    Some(next.filter(|token| !token.trim().is_empty())
                        .ok_or_else(|| r2_xml_error("missing continuation token"))?)
                } else {
                    None
                };
                return Ok((out, token));
            }
            Event::Eof => return Err(r2_xml_error("incomplete object listing")),
            _ => {}
        }
    }
}

fn parse_upload_id_xml(xml: &str) -> AppResult<String> {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event().map_err(r2_xml_error)? {
            Event::Start(start) if start.name().as_ref() == "UploadId" => {
                let value = read_r2_scalar(&mut reader, "UploadId")?;
                if !value.trim().is_empty() {
                    return Ok(value);
                }
                break;
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Err(AppError::Storage(
        "R2 CreateMultipartUpload omitted UploadId".into(),
    ))
}

#[cfg(test)]
mod xml_tests {
    use super::*;

    #[test]
    fn decodes_r2_object_keys_and_upload_ids_without_losing_text() {
        let (objects, next) = parse_list_objects_xml(
            "<ListBucketResult><Contents><Key>a &amp; b&#x2F;c</Key><Size>42</Size>\
             <LastModified>2026-12-04T00:00:00Z</LastModified><Owner><ID>ignored</ID></Owner>\
             </Contents><Contents><Key>next</Key><Size>0</Size></Contents></ListBucketResult>",
        ).unwrap();
        assert_eq!(next, None);
        assert_eq!(objects.len(), 2);
        assert_eq!(objects[0].key, "a & b/c");
        assert_eq!(objects[0].size, 42);
        assert_eq!(objects[0].last_modified, "2026-12-04T00:00:00Z");
        assert_eq!(objects[1].key, "next");

        let upload = "<InitiateMultipartUploadResult><UploadId>ab&#43;c&amp;d=</UploadId></InitiateMultipartUploadResult>";
        assert_eq!(parse_upload_id_xml(upload).unwrap(), "ab+c&d=");
    }

    #[test]
    fn rejects_invalid_r2_scalar_fields() {
        assert!(parse_upload_id_xml("<UploadId>incomplete").is_err());
        assert!(parse_upload_id_xml("<UploadId> </UploadId>").is_err());
        assert!(parse_list_objects_xml("<ListBucketResult><Contents><Key>a</Key><Size>unknown</Size></Contents></ListBucketResult>").is_err());
        assert!(parse_list_objects_xml("<ListBucketResult><IsTruncated>true</IsTruncated></ListBucketResult>").is_err());
    }
}

fn head_r2_object_metadata(
    client: &Client,
    cfg: &R2Config,
    object_key: &str,
) -> AppResult<Option<(u64, BTreeMap<String, String>)>> {
    let path = format!("/{}/{}", cfg.bucket_name.trim(), object_key);
    let resp = signed_r2_request(client, cfg, "HEAD", &path, &BTreeMap::new(), &BTreeMap::new(), &[])?
        .send()
        .map_err(|e| AppError::Storage(format!("R2 HeadObject failed: {e}")))?;
    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        let s = resp.status();
        let b = resp.text().unwrap_or_default();
        return Err(map_r2_error(s, &b));
    }
    let content_len = resp
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let mut meta = BTreeMap::new();
    for (k, v) in resp.headers() {
        let kl = k.as_str().to_ascii_lowercase();
        if let Some(short) = kl.strip_prefix("x-amz-meta-") {
            if let Ok(val) = v.to_str() {
                meta.insert(short.to_string(), val.to_string());
            }
        }
    }
    Ok(Some((content_len, meta)))
}

#[allow(clippy::too_many_arguments)]
pub fn upload_and_verify_backup(
    cfg: &R2Config,
    enc_file_path: &Path,
    business_id: &str,
    business_name: &str,
    backup_id: &str,
    created_at: &str,
    expected_sha256: &str,
    expected_manifest_sha256: &str,
    expected_plaintext_bytes: u64,
    dataset_fingerprint: &str,
) -> AppResult<CloudRemoteBackup> {
    upload_and_verify_backup_with_mode(
        cfg,
        enc_file_path,
        business_id,
        business_name,
        backup_id,
        created_at,
        expected_sha256,
        expected_manifest_sha256,
        expected_plaintext_bytes,
        dataset_fingerprint,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn upload_and_verify_backup_with_mode(
    cfg: &R2Config,
    enc_file_path: &Path,
    business_id: &str,
    business_name: &str,
    backup_id: &str,
    created_at: &str,
    expected_sha256: &str,
    expected_manifest_sha256: &str,
    expected_plaintext_bytes: u64,
    dataset_fingerprint: &str,
    attachments_included: bool,
) -> AppResult<CloudRemoteBackup> {
    let client = http_client()?;
    let transfer_client = transfer_http_client()?;
    let expected_size = fs::metadata(enc_file_path)?.len();
    let object_key = backup_object_key(business_id, backup_id);
    let path = format!("/{}/{}", cfg.bucket_name.trim(), object_key);

    let mut meta_headers = BTreeMap::new();
    meta_headers.insert("content-type".into(), "application/octet-stream".into());
    meta_headers.insert("x-amz-meta-hisab-app-id".into(), "hisab".into());
    meta_headers.insert("x-amz-meta-hisab-business-id".into(), business_id.into());
    meta_headers.insert(
        "x-amz-meta-hisab-business-name".into(),
        business_name.chars().take(80).collect(),
    );
    meta_headers.insert("x-amz-meta-hisab-backup-id".into(), backup_id.into());
    meta_headers.insert("x-amz-meta-hisab-created-at".into(), created_at.into());
    meta_headers.insert("x-amz-meta-hisab-sha256".into(), expected_sha256.into());
    meta_headers.insert(
        "x-amz-meta-hisab-manifest-sha256".into(),
        expected_manifest_sha256.into(),
    );
    meta_headers.insert(
        "x-amz-meta-hisab-plaintext-bytes".into(),
        expected_plaintext_bytes.to_string(),
    );
    meta_headers.insert(
        "x-amz-meta-hisab-fingerprint".into(),
        dataset_fingerprint.into(),
    );
    meta_headers.insert(
        "x-amz-meta-hisab-attachments-included".into(),
        if attachments_included { "true" } else { "false" }.into(),
    );

    if expected_size <= MULTIPART_THRESHOLD_BYTES as u64 {
        let payload_bytes = fs::read(enc_file_path)?;
        let resp = signed_r2_request(
            &transfer_client,
            cfg,
            "PUT",
            &path,
            &BTreeMap::new(),
            &meta_headers,
            &payload_bytes,
        )?
        .send()
        .map_err(|e| AppError::Storage(format!("R2 PutObject upload failed: {e}")))?;
        if !resp.status().is_success() {
            let s = resp.status();
            let b = resp.text().unwrap_or_default();
            return Err(map_r2_error(s, &b));
        }
    } else {
        // Large archive multipart upload streaming 5 MiB chunks from disk with automatic AbortMultipartUpload on failure
        let mut init_q = BTreeMap::new();
        init_q.insert("uploads".into(), String::new());
        let init_resp = signed_r2_request(&client, cfg, "POST", &path, &init_q, &meta_headers, &[])?
            .send()
            .map_err(|e| AppError::Storage(format!("R2 CreateMultipartUpload failed: {e}")))?;
        if !init_resp.status().is_success() {
            let s = init_resp.status();
            let b = init_resp.text().unwrap_or_default();
            return Err(map_r2_error(s, &b));
        }
        let init_xml = init_resp.text().unwrap_or_default();
        let upload_id = parse_upload_id_xml(&init_xml)?;

        let mut etags: Vec<(usize, String)> = Vec::new();
        let upload_res: AppResult<()> = (|| {
            let mut file = File::open(enc_file_path)?;
            let mut chunk_buf = vec![0u8; MULTIPART_CHUNK_BYTES];
            let mut part_num = 1usize;
            loop {
                let n = read_chunk_exact_or_eof(&mut file, &mut chunk_buf)?;
                if n == 0 {
                    break;
                }
                let mut pq = BTreeMap::new();
                pq.insert("partNumber".into(), part_num.to_string());
                pq.insert("uploadId".into(), upload_id.clone());
                let pr = signed_r2_request(&transfer_client, cfg, "PUT", &path, &pq, &BTreeMap::new(), &chunk_buf[..n])?
                    .send()
                    .map_err(|e| AppError::Storage(format!("R2 UploadPart {part_num} failed: {e}")))?;
                if !pr.status().is_success() {
                    let s = pr.status();
                    let b = pr.text().unwrap_or_default();
                    return Err(map_r2_error(s, &b));
                }
                let etag = pr
                    .headers()
                    .get(reqwest::header::ETAG)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("\"part\"")
                    .to_string();
                etags.push((part_num, etag));
                part_num += 1;
            }
            let parts_xml: String = etags
                .iter()
                .map(|(n, et)| format!("<Part><PartNumber>{n}</PartNumber><ETag>{et}</ETag></Part>"))
                .collect();
            let complete_body = format!("<CompleteMultipartUpload>{parts_xml}</CompleteMultipartUpload>");
            let mut cq = BTreeMap::new();
            cq.insert("uploadId".into(), upload_id.clone());
            let cr = signed_r2_request(
                &client,
                cfg,
                "POST",
                &path,
                &cq,
                &BTreeMap::new(),
                complete_body.as_bytes(),
            )?
            .send()
            .map_err(|e| AppError::Storage(format!("R2 CompleteMultipartUpload failed: {e}")))?;
            if !cr.status().is_success() {
                let s = cr.status();
                let b = cr.text().unwrap_or_default();
                return Err(map_r2_error(s, &b));
            }
            Ok(())
        })();

        if let Err(err) = upload_res {
            let mut aq = BTreeMap::new();
            aq.insert("uploadId".into(), upload_id);
            if let Ok(req) = signed_r2_request(&client, cfg, "DELETE", &path, &aq, &BTreeMap::new(), &[]) {
                let _ = req.send();
            }
            return Err(err);
        }
    }

    // Mandatory remote HeadObject verification before rotation is permitted
    let Some((remote_len, remote_meta)) = head_r2_object_metadata(&client, cfg, &object_key)? else {
        return Err(AppError::Validation(
            "R2 upload could not be verified via HeadObject".into(),
        ));
    };
    if remote_len != expected_size {
        return Err(AppError::Validation(format!(
            "R2 uploaded object size mismatch (expected {expected_size}, got {remote_len})"
        )));
    }
    if remote_meta.get("hisab-app-id").map(String::as_str) != Some("hisab")
        || remote_meta.get("hisab-business-id").map(String::as_str) != Some(business_id)
        || remote_meta.get("hisab-sha256").map(String::as_str) != Some(expected_sha256)
    {
        return Err(AppError::Validation(
            "R2 uploaded object ownership/checksum metadata verification failed".into(),
        ));
    }

    Ok(CloudRemoteBackup {
        provider: "cloudflare_r2".to_string(),
        remote_id: object_key.clone(),
        remote_name: format!("{backup_id}.hisab.enc"),
        business_id: business_id.to_string(),
        business_name: business_name.to_string(),
        backup_id: backup_id.to_string(),
        created_at: created_at.to_string(),
        ciphertext_size_bytes: remote_len,
        plaintext_size_bytes: expected_plaintext_bytes,
        ciphertext_sha256: expected_sha256.to_string(),
        manifest_sha256: expected_manifest_sha256.to_string(),
        dataset_fingerprint: dataset_fingerprint.to_string(),
        verified: true,
        attachments_included,
    })
}

pub fn list_managed_backups(
    cfg: &R2Config,
    business_id_filter: Option<&str>,
) -> AppResult<Vec<CloudRemoteBackup>> {
    list_backup_candidates(cfg, business_id_filter, false)
}

pub(crate) fn list_restore_candidates(
    cfg: &R2Config,
    business_id: &str,
) -> AppResult<Vec<CloudRemoteBackup>> {
    list_backup_candidates(cfg, Some(business_id), true)
}

fn list_backup_candidates(
    cfg: &R2Config,
    business_id_filter: Option<&str>,
    include_unverified: bool,
) -> AppResult<Vec<CloudRemoteBackup>> {
    let client = http_client()?;
    let path = format!("/{}", cfg.bucket_name.trim());
    let prefix = match business_id_filter {
        Some(bid) => business_backup_prefix(bid),
        None => all_hisab_prefix().to_string(),
    };
    let mut query = BTreeMap::new();
    query.insert("list-type".into(), "2".into());
    query.insert("max-keys".into(), "100".into());
    query.insert("prefix".into(), prefix);

    let mut entries = Vec::new();
    let mut seen_tokens = HashSet::new();
    loop {
        let resp = signed_r2_request(&client, cfg, "GET", &path, &query, &BTreeMap::new(), &[])?
            .send()
            .map_err(|e| AppError::Storage(format!("R2 ListObjectsV2 failed: {e}")))?;
        if !resp.status().is_success() {
            let status = resp.status();
            return Err(map_r2_error(status, &resp.text().unwrap_or_default()));
        }
        let xml = resp.text().map_err(r2_xml_error)?;
        let (page, next) = parse_list_objects_xml(&xml)?;
        entries.extend(page);
        let Some(next) = next else { break };
        if !seen_tokens.insert(next.clone()) {
            return Err(r2_xml_error("repeated continuation token"));
        }
        query.insert("continuation-token".into(), next);
    }

    let mut out = Vec::new();
    let mut seen_keys = HashSet::new();
    for entry in entries {
        if !entry.key.ends_with(".hisab.enc") || (entry.size == 0 && !include_unverified) || !seen_keys.insert(entry.key.clone()) {
            continue;
        }
        let Some((len, meta)) = head_r2_object_metadata(&client, cfg, &entry.key)? else {
            continue;
        };
        if meta.get("hisab-app-id").map(String::as_str) != Some("hisab") {
            continue;
        }
        let Some(bid) = meta.get("hisab-business-id").cloned() else {
            continue;
        };
        if let Some(filter) = business_id_filter {
            if bid != filter {
                continue;
            }
        }
        let Some(backup_id) = meta.get("hisab-backup-id").cloned() else {
            continue;
        };
        let sha = meta.get("hisab-sha256").cloned().unwrap_or_default();
        let verified = len > 0 && !sha.is_empty();
        if !verified && !include_unverified {
            continue;
        }
        let remote_name = entry
            .key
            .rsplit('/')
            .next()
            .unwrap_or(&entry.key)
            .to_string();
        out.push(CloudRemoteBackup {
            provider: "cloudflare_r2".to_string(),
            remote_id: entry.key,
            remote_name,
            business_id: bid,
            business_name: meta.get("hisab-business-name").cloned().unwrap_or_default(),
            backup_id,
            created_at: meta
                .get("hisab-created-at")
                .cloned()
                .unwrap_or(entry.last_modified),
            ciphertext_size_bytes: len,
            plaintext_size_bytes: meta
                .get("hisab-plaintext-bytes")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0),
            ciphertext_sha256: sha,
            manifest_sha256: meta.get("hisab-manifest-sha256").cloned().unwrap_or_default(),
            dataset_fingerprint: meta.get("hisab-fingerprint").cloned().unwrap_or_default(),
            verified,
            attachments_included: meta
                .get("hisab-attachments-included")
                .map(|v| v != "false")
                .unwrap_or(true),
        });
    }
    sort_remote_backups_desc(&mut out);
    Ok(out)
}

pub fn download_verified_backup(
    cfg: &R2Config,
    backup: &CloudRemoteBackup,
    dest_enc_path: &Path,
) -> AppResult<()> {
    let client = transfer_http_client()?;
    let path = format!("/{}/{}", cfg.bucket_name.trim(), backup.remote_id);
    let mut resp = signed_r2_request(&client, cfg, "GET", &path, &BTreeMap::new(), &BTreeMap::new(), &[])?
        .send()
        .map_err(|e| AppError::Storage(format!("R2 download failed: {e}")))?;
    if !resp.status().is_success() {
        let s = resp.status();
        let b = resp.text().unwrap_or_default();
        return Err(map_r2_error(s, &b));
    }
    if let Some(parent) = dest_enc_path.parent() {
        fs::create_dir_all(parent)?;
    }
    if let Some(expected_len) = resp.content_length() {
        if backup.ciphertext_size_bytes > 0 && expected_len != backup.ciphertext_size_bytes {
            return Err(AppError::Validation(format!(
                "Cloudflare R2 backup size mismatch: expected {} bytes, server advertised {} bytes",
                backup.ciphertext_size_bytes, expected_len
            )));
        }
    }
    let part_path = dest_enc_path.with_extension("part");
    let dl_res: AppResult<()> = (|| {
        let mut out = File::create(&part_path)?;
        let mut buf = [0u8; 64 * 1024];
        let mut downloaded_bytes: u64 = 0;
        loop {
            let n = resp
                .read(&mut buf)
                .map_err(|e| AppError::Storage(format!("R2 download interrupted: {e}")))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            downloaded_bytes = downloaded_bytes.saturating_add(n as u64);
        }
        out.sync_all()?;

        if backup.ciphertext_size_bytes > 0 && downloaded_bytes != backup.ciphertext_size_bytes {
            return Err(AppError::Storage(format!(
                "Cloudflare R2 download truncated: expected {} bytes, got {} bytes",
                backup.ciphertext_size_bytes, downloaded_bytes
            )));
        }

        let got_sha = crate::storage::sha256_file(&part_path)?;
        if !backup.ciphertext_sha256.is_empty()
            && !got_sha.eq_ignore_ascii_case(&backup.ciphertext_sha256)
        {
            return Err(AppError::Validation(
                "Downloaded Cloudflare R2 backup failed SHA-256 verification".into(),
            ));
        }
        if dest_enc_path.exists() {
            let _ = fs::remove_file(dest_enc_path);
        }
        fs::rename(&part_path, dest_enc_path)?;
        Ok(())
    })();
    if dl_res.is_err() {
        let _ = fs::remove_file(&part_path);
    }
    dl_res
}

/// Permanently deletes an eligible Hisab-managed backup object from Cloudflare R2,
/// only after verifying its prefix and HeadObject business ownership metadata.
pub fn delete_managed_backup(
    cfg: &R2Config,
    object_key: &str,
    expected_business_id: &str,
) -> AppResult<()> {
    let required_prefix = business_backup_prefix(expected_business_id);
    if !object_key.starts_with(&required_prefix) || !object_key.ends_with(".hisab.enc") {
        return Err(AppError::Prohibited(format!(
            "Refusing to delete R2 object outside business backup prefix: {object_key}"
        )));
    }
    let client = http_client()?;
    if let Some((_, meta)) = head_r2_object_metadata(&client, cfg, object_key)? {
        if meta.get("hisab-app-id").map(String::as_str) != Some("hisab")
            || meta.get("hisab-business-id").map(String::as_str) != Some(expected_business_id)
        {
            return Err(AppError::Prohibited(format!(
                "Refusing to delete R2 object {object_key}: ownership mismatch"
            )));
        }
    } else {
        return Ok(());
    }

    let path = format!("/{}/{}", cfg.bucket_name.trim(), object_key);
    let resp = signed_r2_request(&client, cfg, "DELETE", &path, &BTreeMap::new(), &BTreeMap::new(), &[])?
        .send()
        .map_err(|e| AppError::Storage(format!("R2 delete object failed: {e}")))?;
    if resp.status() == StatusCode::NOT_FOUND || resp.status().is_success() {
        return Ok(());
    }
    let s = resp.status();
    let b = resp.text().unwrap_or_default();
    Err(map_r2_error(s, &b))
}
