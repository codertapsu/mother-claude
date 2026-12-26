//! Reading from the internet for the Plugins page: answers have a most, and a
//! request says nothing about the person.

/// The whole of an answer, up to `max` bytes.
pub async fn body(mut answer: reqwest::Response, max: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    while let Some(chunk) = answer.chunk().await.map_err(plain)? {
        if out.len() + chunk.len() > max {
            return Err("the answer is too long".into());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// An error without the address it was about.
pub fn plain(e: reqwest::Error) -> String {
    e.without_url().to_string()
}
