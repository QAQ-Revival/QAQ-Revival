//! A web server for tests.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::Arc,
};

/// Answers every connection of a test on this computer. Its thread ends with the process.
pub struct TestServer {
    /// `http://127.0.0.1:<port>`
    pub address: String,
}

impl TestServer {
    /// `answer` gets the whole request as text and returns the whole response.
    pub fn start<B: AsRef<[u8]>>(answer: impl Fn(&str) -> B + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let address = format!("http://{}", listener.local_addr().expect("a bound address"));
        let answer = Arc::new(answer);
        std::thread::spawn(move || {
            for connection in listener.incoming().flatten() {
                let answer = answer.clone();
                std::thread::spawn(move || serve(connection, &*answer));
            }
        });
        Self { address }
    }
}

fn serve<B: AsRef<[u8]>>(mut connection: TcpStream, answer: &impl Fn(&str) -> B) {
    let mut request = Vec::new();
    let mut part = [0; 4096];
    while let Ok(length) = connection.read(&mut part) {
        request.extend_from_slice(&part[..length]);
        let text = String::from_utf8_lossy(&request).into_owned();
        let Some((head, body)) = text.split_once("\r\n\r\n") else {
            if length == 0 { return } else { continue }
        };
        let declared = |line: &str| line.to_lowercase().strip_prefix("content-length:").and_then(|size| size.trim().parse().ok());
        if length == 0 || body.len() >= head.lines().find_map(declared).unwrap_or(0) {
            // One answer per connection, and the client has to know not to use it again.
            let answer = answer(&text);
            let answer = answer.as_ref();
            let status = answer.iter().position(|byte| *byte == b'\n').map_or(0, |end| end + 1);
            let _ = connection.write_all(&[&answer[..status], b"Connection: close\r\n", &answer[status..]].concat());
            return;
        }
    }
}
