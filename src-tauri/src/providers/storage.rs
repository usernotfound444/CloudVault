use super::*;
use anyhow::ensure;
use hmac::{Hmac, Mac};
use quick_xml::{events::Event, Reader};

pub(super) const DAV_QUERY: &str = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:displayname/><d:resourcetype/><d:getcontentlength/><d:quota-available-bytes/><d:quota-used-bytes/></d:prop></d:propfind>"#;

#[derive(Default, Debug)]
pub(super) struct DavItem {
    href: String,
    name: String,
    folder: bool,
    size: Option<u64>,
    pub(super) quota_used: Option<u64>,
    pub(super) quota_available: Option<u64>,
}
pub(super) fn parse_dav(xml: &str) -> Result<Vec<DavItem>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut result = Vec::new();
    let mut item = None;
    let mut tag = String::new();
    loop {
        match reader.read_event()? {
            Event::Start(e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase();
                if name == "response" {
                    item = Some(DavItem::default());
                }
                if name == "collection" {
                    if let Some(i) = item.as_mut() {
                        i.folder = true;
                    }
                }
                tag = name;
            }
            Event::Empty(e) => {
                if e.local_name().as_ref() == b"collection" {
                    if let Some(i) = item.as_mut() {
                        i.folder = true;
                    }
                }
            }
            Event::Text(e) => {
                if let Some(i) = item.as_mut() {
                    let value = e.unescape()?.into_owned();
                    match tag.as_str() {
                        "href" => i.href = value,
                        "displayname" => i.name = value,
                        "getcontentlength" => i.size = value.parse().ok(),
                        "quota-used-bytes" => i.quota_used = value.parse().ok(),
                        "quota-available-bytes" => i.quota_available = value.parse().ok(),
                        _ => {}
                    }
                }
            }
            Event::End(e) => {
                if e.local_name().as_ref() == b"response" {
                    if let Some(i) = item.take() {
                        result.push(i);
                    }
                }
                tag.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(result)
}
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut h = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("HMAC accepts any key length");
    h.update(data);
    h.finalize().into_bytes().to_vec()
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
#[derive(Deserialize)]
struct MultipartStarted {
    #[serde(rename = "UploadId")]
    upload_id: String,
}
#[derive(Deserialize, Default)]
struct S3Contents {
    #[serde(rename = "Key", default)]
    key: String,
    #[serde(rename = "Size", default)]
    size: u64,
}
#[derive(Deserialize, Default)]
struct S3Prefix {
    #[serde(rename = "Prefix", default)]
    prefix: String,
}
#[derive(Deserialize, Default)]
struct S3List {
    #[serde(rename = "Contents", default)]
    contents: Vec<S3Contents>,
    #[serde(rename = "CommonPrefixes", default)]
    prefixes: Vec<S3Prefix>,
    #[serde(rename = "NextContinuationToken", default)]
    next: Option<String>,
}
#[derive(Deserialize)]
struct S3Part {
    #[serde(rename = "PartNumber")]
    number: usize,
    #[serde(rename = "ETag")]
    etag: String,
    #[serde(rename = "Size")]
    size: u64,
}
#[derive(Deserialize)]
struct S3Parts {
    #[serde(rename = "Part", default)]
    parts: Vec<S3Part>,
    #[serde(rename = "IsTruncated", default)]
    truncated: bool,
    #[serde(rename = "NextPartNumberMarker")]
    next: Option<usize>,
}
fn clean_etag(value: &str) -> Result<String> {
    let etag = value.trim_matches('"');
    ensure!(
        !etag.is_empty() && etag.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'),
        "Invalid S3 part identifier"
    );
    Ok(etag.into())
}
impl Provider {
    pub(super) fn dav_url(&self, path: &str) -> Result<Url> {
        let mut url = auth::endpoint(
            self.secret
                .endpoint
                .as_deref()
                .context("Missing WebDAV endpoint")?,
        )?;
        if !path.is_empty() && path != "root" {
            path_ok(path)?;
            let mut segments = url
                .path_segments_mut()
                .map_err(|_| anyhow::anyhow!("Invalid endpoint"))?;
            segments.pop_if_empty();
            for part in path.trim_start_matches('/').split('/') {
                segments.push(part);
            }
        }
        Ok(url)
    }
    pub(super) fn dav_request(&self, method: &str, url: Url) -> Result<reqwest::RequestBuilder> {
        let method = reqwest::Method::from_bytes(method.as_bytes())?;
        let user = self
            .secret
            .username
            .as_deref()
            .context("Missing WebDAV username")?;
        let pass = self
            .secret
            .password
            .as_deref()
            .context("Missing WebDAV password")?;
        Ok(self
            .client
            .request(method, url)
            .header("Authorization", auth::basic_header(user, pass))
            .header("Content-Type", "application/xml; charset=utf-8"))
    }
    pub(super) async fn dav_list(&self, parent: &str) -> Result<Vec<RemoteItem>> {
        let url = self.dav_url(parent)?;
        let r = self
            .dav_request("PROPFIND", url.clone())?
            .header("Depth", "1")
            .body(DAV_QUERY)
            .send()
            .await
            .map_err(req_err)?;
        let items = parse_dav(&auth::checked(r).await?.text().await.map_err(req_err)?)?;
        let base = self.dav_url("")?;
        let base_path = base.path().trim_end_matches('/');
        let mut out = Vec::new();
        for i in items {
            let u = url.join(&i.href)?;
            if u.origin() != base.origin() {
                continue;
            }
            let p = u.path().trim_end_matches('/');
            if p == url.path().trim_end_matches('/') {
                continue;
            }
            let Some(relative) = p.strip_prefix(&format!("{base_path}/")) else {
                continue;
            };
            if path_ok(relative).is_err() {
                continue;
            }
            out.push(RemoteItem {
                id: relative.into(),
                name: if i.name.is_empty() {
                    relative.rsplit('/').next().unwrap_or(relative).into()
                } else {
                    i.name
                },
                folder: i.folder,
                size: i.size,
            });
        }
        Ok(out)
    }
    pub(super) async fn s3_request(
        &self,
        method: &str,
        path: &str,
        query: &[(&str, &str)],
        body: Vec<u8>,
    ) -> Result<Response> {
        if !path.is_empty() {
            path_ok(path)?;
        }
        let endpoint = auth::endpoint(
            self.secret
                .endpoint
                .as_deref()
                .context("Missing S3 endpoint")?,
        )?;
        let bucket = self.secret.bucket.as_deref().context("Missing bucket")?;
        if !bucket
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
        {
            bail!("Invalid bucket name");
        }
        let region = self.secret.region.as_deref().context("Missing region")?;
        let access = self
            .secret
            .username
            .as_deref()
            .context("Missing access key")?;
        let secret = self
            .secret
            .password
            .as_deref()
            .context("Missing secret key")?;
        let mut url = endpoint;
        {
            let mut segments = url
                .path_segments_mut()
                .map_err(|_| anyhow::anyhow!("Invalid endpoint"))?;
            segments.pop_if_empty();
            segments.push(bucket);
            if !path.is_empty() {
                for p in path.trim_start_matches('/').split('/') {
                    segments.push(p);
                }
            }
        }
        let mut params: Vec<_> = query.iter().map(|(k, v)| (encode(k), encode(v))).collect();
        params.sort();
        let canonical_query = params
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("&");
        if !canonical_query.is_empty() {
            url.set_query(Some(&canonical_query));
        }
        let host = match url.port() {
            Some(p) => format!("{}:{p}", url.host_str().unwrap_or("")),
            None => url.host_str().unwrap_or("").into(),
        };
        let now = chrono::Utc::now();
        let date = now.format("%Y%m%d").to_string();
        let timestamp = now.format("%Y%m%dT%H%M%SZ").to_string();
        let payload = format!("{:x}", Sha256::digest(&body));
        let headers =
            format!("host:{host}\nx-amz-content-sha256:{payload}\nx-amz-date:{timestamp}\n");
        let signed = "host;x-amz-content-sha256;x-amz-date";
        let canonical = format!(
            "{method}\n{}\n{canonical_query}\n{headers}\n{signed}\n{payload}",
            url.path()
        );
        let scope = format!("{date}/{region}/s3/aws4_request");
        let string = format!(
            "AWS4-HMAC-SHA256\n{timestamp}\n{scope}\n{:x}",
            Sha256::digest(canonical.as_bytes())
        );
        let kdate = hmac(format!("AWS4{secret}").as_bytes(), date.as_bytes());
        let kregion = hmac(&kdate, region.as_bytes());
        let kservice = hmac(&kregion, b"s3");
        let ksign = hmac(&kservice, b"aws4_request");
        let signature = hex(&hmac(&ksign, string.as_bytes()));
        let authorization=format!("AWS4-HMAC-SHA256 Credential={access}/{scope}, SignedHeaders={signed}, Signature={signature}");
        Ok(self
            .client
            .request(reqwest::Method::from_bytes(method.as_bytes())?, url)
            .header("Host", host)
            .header("x-amz-date", timestamp)
            .header("x-amz-content-sha256", payload)
            .header("Authorization", authorization)
            .body(body)
            .send()
            .await
            .map_err(req_err)?)
    }
    pub(super) async fn s3_upload(
        &self,
        path: &str,
        file: &Path,
        session_id: &str,
    ) -> Result<String> {
        let mut f = tokio::fs::File::open(file).await?;
        let total = f.metadata().await?.len();
        if total <= CHUNK as u64 {
            let mut data = Vec::with_capacity(total as usize);
            f.read_to_end(&mut data).await?;
            auth::checked(self.s3_request("PUT", path, &[], data).await?).await?;
            return Ok(path.into());
        }
        let mut s = if let Some(mut s) = session_load(session_id) {
            let mut marker: Option<usize> = None;
            s.offset = 0;
            loop {
                let marker_text = marker.map(|n| n.to_string());
                let mut query = vec![("uploadId", s.url.as_str())];
                if let Some(m) = marker_text.as_deref() {
                    query.push(("part-number-marker", m));
                }
                let response = self.s3_request("GET", path, &query, vec![]).await?;
                if !response.status().is_success() {
                    session_clear(session_id);
                    bail!("S3 upload session expired. Retry the backup.");
                }
                let page: S3Parts =
                    quick_xml::de::from_str(&response.text().await.map_err(req_err)?)?;
                for p in page.parts {
                    ensure!(p.number == s.parts.len() + 1, "Invalid S3 part sequence");
                    s.parts.push(clean_etag(&p.etag)?);
                    s.offset = s
                        .offset
                        .checked_add(p.size)
                        .context("Invalid S3 part size")?;
                }
                if !page.truncated {
                    break;
                }
                let next = page.next.context("Missing S3 part marker")?;
                ensure!(marker.is_none_or(|m| next > m), "Invalid S3 part marker");
                marker = Some(next);
            }
            s
        } else {
            let r = auth::checked(
                self.s3_request("POST", path, &[("uploads", "")], vec![])
                    .await?,
            )
            .await?;
            let parsed: MultipartStarted =
                quick_xml::de::from_str(&r.text().await.map_err(req_err)?)?;
            let s = Session {
                url: parsed.upload_id,
                offset: 0,
                parts: vec![],
            };
            session_save(session_id, &s)?;
            s
        };
        if s.offset > total || s.parts.len() > 10000 {
            session_clear(session_id);
            bail!("Invalid multipart checkpoint");
        }
        use tokio::io::AsyncSeekExt;
        f.seek(std::io::SeekFrom::Start(s.offset)).await?;
        let mib = 1024 * 1024u64;
        let part_size = ((total.div_ceil(10000)).max(CHUNK as u64)).div_ceil(mib) * mib;
        ensure!(
            part_size <= 1024 * mib,
            "File exceeds the supported S3 multipart size"
        );
        while s.offset < total {
            let n = (total - s.offset).min(part_size) as usize;
            let mut data = vec![0; n];
            f.read_exact(&mut data).await?;
            let part = (s.parts.len() + 1).to_string();
            if s.parts.len() >= 10000 {
                bail!("S3 multipart limit reached");
            }
            let r = auth::checked(
                self.s3_request(
                    "PUT",
                    path,
                    &[("partNumber", &part), ("uploadId", &s.url)],
                    data,
                )
                .await?,
            )
            .await?;
            let etag = clean_etag(
                r.headers()
                    .get("etag")
                    .and_then(|h| h.to_str().ok())
                    .context("Missing part checksum")?,
            )?;
            s.parts.push(etag);
            s.offset += n as u64;
            session_save(session_id, &s)?;
        }
        let mut xml = String::from("<CompleteMultipartUpload>");
        for (i, etag) in s.parts.iter().enumerate() {
            xml.push_str(&format!(
                "<Part><PartNumber>{}</PartNumber><ETag>\"{etag}\"</ETag></Part>",
                i + 1
            ));
        }
        xml.push_str("</CompleteMultipartUpload>");
        let r = auth::checked(
            self.s3_request("POST", path, &[("uploadId", &s.url)], xml.into_bytes())
                .await?,
        )
        .await?;
        let body = r.text().await.map_err(req_err)?;
        if body.contains("<Error>") {
            bail!("S3 could not complete the multipart upload");
        }
        session_clear(session_id);
        Ok(path.into())
    }
    pub(super) async fn s3_list(&self, parent: &str) -> Result<Vec<RemoteItem>> {
        let prefix = if parent == "root" || parent.is_empty() {
            String::new()
        } else {
            path_ok(parent)?;
            format!("{}/", parent.trim_end_matches('/'))
        };
        let mut next: Option<String> = None;
        let mut out = Vec::new();
        loop {
            let mut query = vec![
                ("list-type", "2"),
                ("prefix", prefix.as_str()),
                ("delimiter", "/"),
            ];
            if let Some(n) = &next {
                query.push(("continuation-token", n));
            }
            let r = auth::checked(self.s3_request("GET", "", &query, vec![]).await?).await?;
            let list: S3List = quick_xml::de::from_str(&r.text().await.map_err(req_err)?)?;
            for item in list.contents {
                if item.key == prefix || path_ok(&item.key).is_err() {
                    continue;
                }
                let name = item
                    .key
                    .strip_prefix(&prefix)
                    .unwrap_or(&item.key)
                    .to_string();
                out.push(RemoteItem {
                    id: item.key,
                    name,
                    folder: false,
                    size: Some(item.size),
                });
            }
            for item in list.prefixes {
                let id = item.prefix.trim_end_matches('/').to_string();
                if path_ok(&id).is_err() {
                    continue;
                }
                let name = id.strip_prefix(&prefix).unwrap_or(&id).to_string();
                out.push(RemoteItem {
                    id,
                    name,
                    folder: true,
                    size: None,
                });
            }
            next = list.next;
            if next.is_none() {
                break;
            }
        }
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dav_multistatus() -> Result<()> {
        let items = parse_dav(
            r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/vault/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype><d:quota-used-bytes>12</d:quota-used-bytes></d:prop></d:propstat></d:response></d:multistatus>"#,
        )?;
        assert_eq!(items.len(), 1);
        assert!(items[0].folder);
        assert_eq!(items[0].quota_used, Some(12));
        Ok(())
    }
    #[test]
    fn signing_encoding() {
        assert_eq!(encode("a b/+"), "a%20b%2F%2B");
    }
}
