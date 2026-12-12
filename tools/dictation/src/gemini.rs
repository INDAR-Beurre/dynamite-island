use anyhow::{anyhow, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::time::Duration;

const DEFAULT_URL: &str = "https://generativelanguage.googleapis.com/v1beta/interactions";

pub fn transcribe(api_key: &str, endpoint: &str, samples: &[f32]) -> Result<String> {
    transcribe_with_retry(api_key, endpoint, samples, Duration::from_millis(500))
}

fn transcribe_with_retry(
    api_key: &str,
    endpoint: &str,
    samples: &[f32],
    retry_delay: Duration,
) -> Result<String> {
    if samples.is_empty() {
        return Err(anyhow!("no audio captured"));
    }
    let endpoint = if endpoint.is_empty() {
        DEFAULT_URL
    } else {
        endpoint
    };
    let body = serde_json::to_vec(&serde_json::json!({
        "model": "gemini-transcribe-1",
        "input": [{
            "type": "audio",
            "mime_type": "audio/wav",
            "data": STANDARD.encode(to_wav(samples))
        }],
        "store": false
    }))?;
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(120))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    for attempt in 0..3 {
        let response = client
            .post(endpoint)
            .header("x-goog-api-key", api_key)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.clone())
            .send();
        let resp = match response {
            Ok(response) => response,
            Err(error)
                if attempt < 2
                    && (error.is_connect() || error.is_timeout() || error.is_request()) =>
            {
                eprintln!(
                    "static-dictation: request interrupted; retrying ({}/3)",
                    attempt + 2
                );
                std::thread::sleep(retry_delay * (1 << attempt));
                continue;
            }
            Err(error) => return Err(error).context("Gemini request failed"),
        };
        let status = resp.status();
        let retry_after = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|header| header.to_str().ok())
            .and_then(|header| header.parse::<u64>().ok())
            .map(|seconds| Duration::from_secs(seconds.min(10)))
            .unwrap_or(retry_delay * (1 << attempt));
        let body = match resp.text() {
            Ok(body) => body,
            Err(_) if attempt < 2 => {
                std::thread::sleep(retry_delay * (1 << attempt));
                continue;
            }
            Err(error) => return Err(error).context("Gemini response read failed"),
        };
        if attempt < 2
            && (status.is_server_error() || status.as_u16() == 429 || status.as_u16() == 408)
        {
            eprintln!(
                "static-dictation: server returned {status}; retrying ({}/3)",
                attempt + 2
            );
            std::thread::sleep(retry_after);
            continue;
        }
        if !status.is_success() {
            let snippet: String = body
                .replace(api_key, "[REDACTED]")
                .chars()
                .take(300)
                .collect();
            return Err(anyhow!("Gemini error {}: {}", status, snippet));
        }
        let value: serde_json::Value = match serde_json::from_str(&body) {
            Ok(value) => value,
            Err(_) if attempt < 2 => {
                std::thread::sleep(retry_delay * (1 << attempt));
                continue;
            }
            Err(error) => return Err(error).context("Gemini bad json"),
        };
        match parse_transcript(&value) {
            TranscriptResult::Text(text) => return Ok(text),
            TranscriptResult::NoSpeech => return Ok(String::new()),
            TranscriptResult::BlankStep | TranscriptResult::Missing if attempt < 2 => {
                std::thread::sleep(retry_delay * (1 << attempt));
                continue;
            }
            TranscriptResult::BlankStep => return Ok(String::new()),
            TranscriptResult::Missing => {
                return Err(anyhow!(
                    "Gemini response missing completed transcript after retries"
                ))
            }
        }
    }
    Err(anyhow!("Gemini retries exhausted"))
}

enum TranscriptResult {
    Text(String),
    NoSpeech,
    BlankStep,
    Missing,
}

fn parse_transcript(value: &serde_json::Value) -> TranscriptResult {
    if value.get("status").and_then(|v| v.as_str()) != Some("completed") {
        return TranscriptResult::Missing;
    }
    let Some(steps) = value.get("steps").and_then(|v| v.as_array()) else {
        // Interactions API returns status=completed with total_output_tokens=0
        // and no steps array when the audio contains no intelligible speech.
        if value
            .pointer("/usage/total_output_tokens")
            .and_then(|v| v.as_u64())
            == Some(0)
        {
            return TranscriptResult::NoSpeech;
        }
        return TranscriptResult::Missing;
    };
    let mut transcript = Vec::new();
    for step in steps {
        if step.get("type").and_then(|kind| kind.as_str()) != Some("model_output") {
            continue;
        }
        let Some(contents) = step.get("content").and_then(|v| v.as_array()) else {
            return TranscriptResult::Missing;
        };
        for content in contents {
            if content.get("type").and_then(|kind| kind.as_str()) == Some("text") {
                let Some(t) = content.get("text").and_then(|v| v.as_str()) else {
                    return TranscriptResult::Missing;
                };
                transcript.push(t);
            }
        }
    }
    if transcript.is_empty() {
        return TranscriptResult::Missing;
    }
    let joined = transcript.join(" ").trim().to_string();
    if joined.is_empty() {
        TranscriptResult::BlankStep
    } else {
        TranscriptResult::Text(joined)
    }
}

#[cfg(test)]
fn transcript_text(value: &serde_json::Value) -> Option<String> {
    match parse_transcript(value) {
        TranscriptResult::Text(t) => Some(t),
        TranscriptResult::BlankStep => Some(String::new()),
        TranscriptResult::NoSpeech | TranscriptResult::Missing => None,
    }
}

pub(crate) fn to_wav(samples: &[f32]) -> Vec<u8> {
    let data_len = samples.len() * 2;
    let mut out = Vec::with_capacity(44 + data_len);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // channels
    out.extend_from_slice(&16000u32.to_le_bytes());
    out.extend_from_slice(&(16000 * 2u32).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    for sample in samples {
        let clamped = sample.clamp(-1.0, 1.0);
        let value: i16 = (clamped * i16::MAX as f32) as i16;
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{to_wav, transcribe_with_retry, transcript_text};
    use base64::{engine::general_purpose::STANDARD, Engine};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    fn mock_server(responses: Vec<(u16, &str)>) -> (String, std::thread::JoinHandle<usize>) {
        let responses: Vec<_> = responses
            .into_iter()
            .map(|(status, body)| (status, body.to_string()))
            .collect();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            let mut requests = 0;
            for (status, body) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut request = Vec::new();
                let mut chunk = [0; 2048];
                loop {
                    let count = stream.read(&mut chunk).unwrap();
                    assert!(count > 0);
                    request.extend_from_slice(&chunk[..count]);
                    if let Some(header_end) =
                        request.windows(4).position(|bytes| bytes == b"\r\n\r\n")
                    {
                        let headers = String::from_utf8_lossy(&request[..header_end]);
                        let length: usize = headers
                            .lines()
                            .find_map(|line| {
                                line.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|length| length.trim().parse().unwrap())
                            })
                            .unwrap();
                        if request.len() >= header_end + 4 + length {
                            assert!(headers.contains("x-goog-api-key: test"));
                            assert!(!headers.contains("Authorization:"));
                            let payload: serde_json::Value =
                                serde_json::from_slice(&request[header_end + 4..]).unwrap();
                            assert_eq!(payload["model"], "gemini-transcribe-1");
                            assert_eq!(payload["store"], false);
                            assert_eq!(payload["input"][0]["mime_type"], "audio/wav");
                            let audio = STANDARD
                                .decode(payload["input"][0]["data"].as_str().unwrap())
                                .unwrap();
                            assert_eq!(audio, to_wav(&[0.1; 1600]));
                            break;
                        }
                    }
                }
                write!(stream, "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                requests += 1;
            }
            requests
        });
        (endpoint, thread)
    }

    fn response(text: &str) -> String {
        serde_json::json!({
            "status": "completed",
            "steps": [{"type": "model_output", "content": [{"type": "text", "text": text}]}]
        })
        .to_string()
    }

    #[test]
    fn temporary_failures_retry_the_same_audio() {
        let (endpoint, server) = mock_server(vec![
            (503, "unavailable"),
            (429, "rate limited"),
            (200, &response("recovered")),
        ]);
        let text = transcribe_with_retry("test", &endpoint, &[0.1; 1600], Duration::ZERO).unwrap();
        assert_eq!(text, "recovered");
        assert_eq!(server.join().unwrap(), 3);
    }

    #[test]
    fn authentication_errors_are_not_retried() {
        let (endpoint, server) = mock_server(vec![(401, "invalid key")]);
        let error =
            transcribe_with_retry("test", &endpoint, &[0.1; 1600], Duration::ZERO).unwrap_err();
        assert!(error.to_string().contains("401"));
        assert_eq!(server.join().unwrap(), 1);
    }

    #[test]
    fn empty_transcription_is_retried() {
        let (endpoint, server) =
            mock_server(vec![(200, &response(" ")), (200, &response("hello"))]);
        assert_eq!(
            transcribe_with_retry("test", &endpoint, &[0.1; 1600], Duration::ZERO).unwrap(),
            "hello"
        );
        assert_eq!(server.join().unwrap(), 2);
    }

    #[test]
    fn temporary_failures_stop_after_three_attempts() {
        let (endpoint, server) = mock_server(vec![(503, "unavailable"); 3]);
        assert!(transcribe_with_retry("test", &endpoint, &[0.1; 1600], Duration::ZERO).is_err());
        assert_eq!(server.join().unwrap(), 3);
    }

    #[test]
    fn malformed_success_response_is_retried() {
        let (endpoint, server) = mock_server(vec![(200, "{"), (200, &response("recovered"))]);
        assert_eq!(
            transcribe_with_retry("test", &endpoint, &[0.1; 1600], Duration::ZERO).unwrap(),
            "recovered"
        );
        assert_eq!(server.join().unwrap(), 2);
    }

    #[test]
    fn joins_text_and_ignores_annotations_and_non_output_steps() {
        let value = serde_json::json!({
            "status": "completed",
            "steps": [
                {"type": "model_thought", "content": [{"type": "text", "text": "ignore"}]},
                {"type": "model_output", "content": [
                    {"type": "text", "text": "Hello", "annotations": [{"text": "duplicate"}]},
                    {"type": "text", "text": "world."}
                ]}
            ]
        });
        assert_eq!(transcript_text(&value).as_deref(), Some("Hello world."));
    }

    #[test]
    fn completed_zero_output_without_steps_is_no_speech_not_error() {
        let body = serde_json::json!({
            "status": "completed",
            "usage": {"total_output_tokens": 0},
            "object": "interaction",
            "model": "gemini-transcribe-1"
        })
        .to_string();
        let (endpoint, server) = mock_server(vec![(200, &body)]);
        let text = transcribe_with_retry("test", &endpoint, &[0.1; 1600], Duration::ZERO).unwrap();
        assert_eq!(text, "");
        assert_eq!(server.join().unwrap(), 1);
    }

    #[test]
    fn incomplete_transcript_is_not_delivered() {
        let mut value: serde_json::Value = serde_json::from_str(&response("partial")).unwrap();
        value["status"] = "in_progress".into();
        assert_eq!(transcript_text(&value), None);
    }

    #[test]
    fn api_error_does_not_expose_key() {
        let (endpoint, server) = mock_server(vec![(403, "invalid key: test")]);
        let error =
            transcribe_with_retry("test", &endpoint, &[0.1; 1600], Duration::ZERO).unwrap_err();
        assert!(!error.to_string().contains("test"));
        assert!(error.to_string().contains("[REDACTED]"));
        assert_eq!(server.join().unwrap(), 1);
    }

    #[test]
    fn header() {
        let samples = [0.5f32; 10];
        let w = to_wav(&samples);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..12], b"WAVE");
        assert_eq!(w.len(), 44 + 2 * samples.len());
        let size = u32::from_le_bytes([w[40], w[41], w[42], w[43]]);
        assert_eq!(size as usize, 2 * samples.len());
    }

    #[test]
    fn clamp() {
        assert_eq!(to_wav(&[2.0, -2.0]), to_wav(&[1.0, -1.0]));
    }

    #[test]
    fn empty() {
        let w = to_wav(&[]);
        assert_eq!(w.len(), 44);
        let size = u32::from_le_bytes([w[40], w[41], w[42], w[43]]);
        assert_eq!(size, 0);
    }
}
