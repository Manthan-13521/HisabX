use crate::error::{AppError, AppResult};
use reqwest::{blocking::Response, header, StatusCode};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
};

/// Resume a dropped body once, only when the provider can identify the same
/// immutable representation. The caller still authenticates the staged archive
/// and its manifest before installing any database.
pub(super) fn download_to_file(
    destination: &Path,
    expected_bytes: u64,
    expected_sha256: &str,
    mut request: impl FnMut(Option<(u64, &str)>) -> AppResult<Response>,
) -> AppResult<()> {
    let mut response = request(None)?;
    if response.status() != StatusCode::OK
        || (expected_bytes > 0 && response.content_length().is_some_and(|n| n != expected_bytes))
    {
        return Err(AppError::Validation("Backup download size or response is invalid".into()));
    }
    let tag = strong_etag(&response).map(str::to_owned);
    let parent = destination.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut staged = tempfile::Builder::new().prefix(".hisab-download-").tempfile_in(parent)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut received = 0u64;
    let mut may_resume = tag.filter(|_| expected_bytes > 0 && !expected_sha256.is_empty());

    loop {
        let interruption = match response.read(&mut buffer) {
            Ok(0) if expected_bytes == 0 || received == expected_bytes => break,
            Ok(0) => io::Error::new(io::ErrorKind::UnexpectedEof, "backup response ended early"),
            Ok(n) => {
                received = received.saturating_add(n as u64);
                if expected_bytes > 0 && received > expected_bytes {
                    return Err(AppError::Validation("Backup download exceeded its declared size".into()));
                }
                staged.write_all(&buffer[..n])?;
                hash.update(&buffer[..n]);
                continue;
            }
            Err(error) => error,
        };
        let Some(etag) = may_resume.take().filter(|_| received > 0 && received < expected_bytes) else {
            return Err(AppError::Storage(format!("Backup download interrupted: {interruption}")));
        };
        let next = request(Some((received, &etag)))?;
        let expected_range = format!("bytes {received}-{}/{expected_bytes}", expected_bytes - 1);
        if next.status() != StatusCode::PARTIAL_CONTENT
            || strong_etag(&next) != Some(etag.as_str())
            || next.headers().get(header::CONTENT_RANGE).and_then(|v| v.to_str().ok()) != Some(expected_range.as_str())
            || next.content_length().is_some_and(|n| n != expected_bytes - received)
        {
            return Err(AppError::Validation("Backup changed or the provider rejected the resume range".into()));
        }
        response = next;
    }

    if !expected_sha256.is_empty() && !hex::encode(hash.finalize()).eq_ignore_ascii_case(expected_sha256) {
        return Err(AppError::Validation("Downloaded backup failed SHA-256 verification".into()));
    }
    staged.as_file().sync_all()?;
    staged.persist(destination).map_err(|error| AppError::from(error.error))?;
    Ok(())
}

fn strong_etag(response: &Response) -> Option<&str> {
    response.headers().get(header::ETAG).and_then(|v| v.to_str().ok())
        .filter(|etag| etag.len() >= 2 && etag.starts_with('"') && etag.ends_with('"'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread};

    #[test]
    fn checked_range_retry_publishes_matching_bytes_and_rejects_a_changed_object() {
        for changed in [false, true] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/", listener.local_addr().unwrap());
            listener.set_nonblocking(true).unwrap();
            let server = thread::spawn(move || {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
                for index in 0..2 {
                    let mut socket = loop {
                        match listener.accept() {
                            Ok((socket, _)) => break socket,
                            Err(error) if error.kind() == io::ErrorKind::WouldBlock
                                && std::time::Instant::now() < deadline =>
                            {
                                thread::sleep(std::time::Duration::from_millis(5));
                            }
                            Err(error) => panic!("Test did not receive request {index}: {error}"),
                        }
                    };
                    socket.set_nonblocking(false).unwrap();
                    socket.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
                    let mut head = Vec::new();
                    let mut byte = [0];
                    while !head.ends_with(b"\r\n\r\n") {
                        socket.read_exact(&mut byte).unwrap();
                        head.push(byte[0]);
                    }
                    if index == 0 {
                        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nETag: \"one\"\r\nConnection: close\r\n\r\nabc").unwrap();
                    } else {
                        let head = String::from_utf8(head).unwrap().to_ascii_lowercase();
                        assert!(head.contains("range: bytes=3-\r\n"));
                        assert!(head.contains("if-match: \"one\"\r\n"));
                        let etag = if changed { "two" } else { "one" };
                        write!(socket, "HTTP/1.1 206 Partial Content\r\nContent-Length: 3\r\nContent-Range: bytes 3-5/6\r\nETag: \"{etag}\"\r\nConnection: close\r\n\r\ndef").unwrap();
                    }
                }
            });
            let temp = tempfile::tempdir().unwrap();
            let dest = temp.path().join("backup.enc");
            let client = reqwest::blocking::Client::builder().no_proxy()
                .timeout(std::time::Duration::from_secs(5)).build().unwrap();
            let digest = hex::encode(Sha256::digest(b"abcdef"));
            let result = download_to_file(&dest, 6, &digest, |range| {
                let mut request = client.get(&url);
                if let Some((offset, etag)) = range {
                    request = request.header(header::RANGE, format!("bytes={offset}-")).header(header::IF_MATCH, etag);
                }
                request.send().map_err(|err| AppError::Storage(err.to_string()))
            });
            server.join().unwrap();
            if changed {
                assert!(result.is_err());
                assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
            } else {
                result.unwrap();
                assert_eq!(fs::read(dest).unwrap(), b"abcdef");
            }
        }
    }
}
