//! Server-sent events: call `f` with the data of each event as it arrives.

use futures_util::StreamExt;

/// Returns when the stream ends or `f` returns `Ok(false)`.
pub async fn each_data(resp: reqwest::Response, mut f: impl FnMut(&str) -> anyhow::Result<bool>) -> anyhow::Result<()> {
    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    let mut data = String::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        buf.extend_from_slice(&chunk);
        while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\n', '\r']);
            if line.is_empty() {
                if !data.is_empty() {
                    let d = std::mem::take(&mut data);
                    if !f(&d)? {
                        return Ok(());
                    }
                }
                continue;
            }
            if let Some(rest) = line.strip_prefix("data:") {
                if !data.is_empty() {
                    data.push('\n');
                }
                data.push_str(rest.strip_prefix(' ').unwrap_or(rest));
            }
            // "event:", "id:", ":" comments: the data carries the type.
        }
    }
    if !data.is_empty() {
        f(&data)?;
    }
    Ok(())
}
