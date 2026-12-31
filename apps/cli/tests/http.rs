use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use metabiblos_model::{Book, normalize_ids};
use serde_json::{Value, json};

const TOKEN: &str = "test-token-0123456789";

struct Server {
    child: Child,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Reply {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&self.body)))
    }
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| {
            let (n, v) = l.split_once(':')?;
            n.eq_ignore_ascii_case(name).then(|| v.trim())
        })
    }
    fn error(&self) -> (u16, String) {
        (self.status, self.json()["error"]["code"].as_str().unwrap().to_owned())
    }
}

fn start(data: &Path) -> Server {
    let mut child = Command::new(env!("CARGO_BIN_EXE_metabiblos"))
        .args(["serve", "--bind", "127.0.0.1:0"])
        // Where the system keeps temporary files, by platform.
        .envs(["TMPDIR", "TMP", "TEMP"].map(|name| (name, data)))
        .env("METABIBLOS_TOKEN", TOKEN)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    while !line.contains("http://") {
        line.clear();
        assert!(out.read_line(&mut line).unwrap() > 0, "server did not start");
    }
    let port = line.split("127.0.0.1:").nth(1).unwrap().split('/').next().unwrap().parse().unwrap();
    std::thread::spawn(move || std::io::copy(&mut out, &mut std::io::sink()));
    Server { child, port }
}

impl Server {
    fn raw(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Reply {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let mut head =
            format!("{method} {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
        if !headers.iter().any(|h| h.0 == "Host") {
            head += &format!("Host: 127.0.0.1:{}\r\n", self.port);
        }
        for (n, v) in headers {
            head += &format!("{n}: {v}\r\n");
        }
        stream.write_all((head + "\r\n").as_bytes()).unwrap();
        // The server may refuse a body early and close; the reply still matters.
        let _ = stream.write_all(body);
        let mut bytes = vec![];
        let _ = stream.read_to_end(&mut bytes);
        let split = bytes.windows(4).position(|w| w == b"\r\n\r\n").expect("reply head");
        let head = String::from_utf8_lossy(&bytes[..split]).into_owned();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        Reply { status, head, body: bytes[split + 4..].to_vec() }
    }
    fn send(&self, method: &str, path: &str, extra: &[(&str, &str)], body: &[u8]) -> Reply {
        let cookie = format!("mbb_{}={TOKEN}", self.port);
        let mut headers = vec![("Cookie", cookie.as_str()), ("X-Metabiblos", "1")];
        headers.extend(extra);
        self.raw(method, path, &headers, body)
    }
    fn get(&self, path: &str) -> Reply {
        self.send("GET", path, &[], b"")
    }
    fn upload(&self, name: &str, bytes: &[u8]) -> Reply {
        let mut body =
            format!("--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\r\n")
                .into_bytes();
        body.extend(bytes);
        body.extend(b"\r\n--B--\r\n");
        self.send("POST", "/api/v1/imports", &[("Content-Type", "multipart/form-data; boundary=B")], &body)
    }
    fn wait(&self, reply: &Reply) -> Value {
        assert_eq!(reply.status, 202, "{}", String::from_utf8_lossy(&reply.body));
        let path = format!("/api/v1/jobs/{}", reply.json()["jobId"].as_str().unwrap());
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let job = self.get(&path).json();
            if !matches!(job["state"].as_str(), Some("queued" | "running")) {
                return job;
            }
            assert!(Instant::now() < deadline, "{job}");
            std::thread::sleep(Duration::from_millis(30));
        }
    }
    fn import(&self, name: &str) -> String {
        let job = self.wait(&self.upload(name, &fixture(name)));
        assert_eq!(job["state"], "succeeded", "{job}");
        job["projectId"].as_str().unwrap().to_owned()
    }
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(name)).unwrap()
}

/// What the running server keeps, apart from its own lock and export folder.
fn open_folders(data: &Path) -> usize {
    let session = std::fs::read_dir(data).unwrap().next().unwrap().unwrap().path();
    std::fs::read_dir(session).unwrap().count() - 2
}

#[test]
fn whole_workflow_and_nothing_kept() {
    let data = tempfile::tempdir().unwrap();
    let server = start(data.path());
    let id = server.import("sample.epub");
    let base = format!("/api/v1/projects/{id}");
    let reply = server.get(&format!("{base}/document"));
    let tag = reply.header("etag").unwrap().to_owned();
    let mut book: Book = serde_json::from_slice(&reply.body).unwrap();

    // The CLI and the server agree on every fixture they both read.
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("p.mbb");
    let cli = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_metabiblos")).args(args).output().unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/sample.epub");
    cli(&["import", source.to_str().unwrap(), "--project", project.to_str().unwrap()]);
    let from_cli: Book =
        serde_json::from_slice(&cli(&["inspect", project.to_str().unwrap(), "--json"]).stdout).unwrap();
    assert_eq!(normalize_ids(&from_cli), normalize_ids(&book));

    book.metadata.title = "Renamed".into();
    let body = serde_json::to_vec(&book).unwrap();
    let doc = format!("{base}/document");
    assert_eq!(server.send("PUT", &doc, &[], &body).error(), (400, "IF_MATCH_REQUIRED".into()));
    let saved = server.send("PUT", &doc, &[("If-Match", &tag)], &body);
    assert_eq!(saved.status, 200);
    assert_eq!(
        server.send("PUT", &doc, &[("If-Match", &tag)], &body).error(),
        (412, "STALE_REVISION".into())
    );
    let tag = saved.header("etag").unwrap().to_owned();
    assert_eq!(server.send("PUT", &doc, &[("If-Match", &tag)], b"{").error().0, 400);
    let mut bad: Value = serde_json::from_slice(&body).unwrap();
    bad["chapters"][0]["blocks"][0]["inlines"] =
        json!([{"type": "link", "href": "javascript:x", "children": []}]);
    let bad = serde_json::to_vec(&bad).unwrap();
    assert_eq!(server.send("PUT", &doc, &[("If-Match", &tag)], &bad).error(), (422, "INVALID_MODEL".into()));

    let mut theme = server.get("/api/v1/themes").json()["themes"][1].clone();
    let theme_path = format!("{base}/theme");
    let reply = server.send("PUT", &theme_path, &[("If-Match", &tag)], theme.to_string().as_bytes());
    assert_eq!(reply.status, 200);
    theme["colors"]["text"] = json!("red;}</style>");
    let reply = server.send(
        "PUT",
        &theme_path,
        &[("If-Match", reply.header("etag").unwrap())],
        theme.to_string().as_bytes(),
    );
    assert_eq!(reply.error(), (422, "INVALID_THEME".into()));

    let preview = server.send("POST", &format!("{base}/preview"), &[], b"{}").json();
    let page = server.get(preview["url"].as_str().unwrap());
    assert!(page.header("content-security-policy").unwrap().starts_with("sandbox allow-scripts;"));
    assert!(String::from_utf8_lossy(&page.body).contains("Renamed"));

    let job = server.wait(&server.send("POST", &format!("{base}/exports"), &[], br#"{"format":"site"}"#));
    assert_eq!(job["artifact"]["filename"], "renamed.zip");
    let download = format!("/api/v1/exports/{}/download", job["artifact"]["exportId"].as_str().unwrap());
    let file = server.get(&download);
    assert!(file.body.starts_with(b"PK"));
    assert_eq!(file.header("content-disposition"), Some("attachment; filename=\"renamed.zip\""));
    let asset = server.get(&format!("{base}/assets/{}", book.assets[0].id));
    assert_eq!((asset.status, asset.header("content-type")), (200, Some("image/png")));

    let other = server.import("sample.md");
    let crossed = format!("/api/v1/projects/{other}/assets/{}", book.assets[0].id);
    assert_eq!(server.get(&crossed).status, 404, "assets do not leak between books");
    assert_eq!(open_folders(data.path()), 2);
    let listed = server.get("/api/v1/projects").json();
    assert_eq!(listed["projects"][1], json!({"id": id, "title": "Renamed"}));

    // Nothing outlives the server: the next one removes what a killed one left.
    drop(server);
    let server = start(data.path());
    assert_eq!(server.get(&base).error(), (404, "BOOK_CLOSED".into()));
    assert_eq!(open_folders(data.path()), 0);
}

#[cfg(unix)]
#[test]
fn a_stop_request_deletes_open_books() {
    for signal in ["-TERM", "-HUP", "-INT"] {
        let data = tempfile::tempdir().unwrap();
        let mut server = start(data.path());
        server.import("sample.md");
        assert_eq!(open_folders(data.path()), 1);
        assert!(
            Command::new("kill").args([signal, &server.child.id().to_string()]).status().unwrap().success()
        );
        assert!(server.child.wait().unwrap().success(), "{signal}");
        assert_eq!(std::fs::read_dir(data.path()).unwrap().count(), 0, "{signal}");
    }
}

#[test]
fn only_the_studio_can_talk_to_the_server() {
    let data = tempfile::tempdir().unwrap();
    let server = start(data.path());
    let cookie = format!("mbb_{}={TOKEN}", server.port);
    let cookie = ("Cookie", cookie.as_str());
    let list = "/api/v1/themes";
    assert_eq!(server.raw("GET", list, &[], b"").error(), (401, "UNAUTHENTICATED".into()));
    let wrong = format!("mbb_{}=wrong", server.port);
    assert_eq!(server.raw("GET", list, &[("Cookie", &wrong)], b"").status, 401);
    let rebind = format!("evil.example:{}", server.port);
    assert_eq!(
        server.raw("GET", list, &[cookie, ("Host", &rebind)], b"").error(),
        (403, "ORIGIN_DENIED".into())
    );
    for origin in ["https://evil.example", "null", "http://127.0.0.1:1"] {
        assert_eq!(server.raw("GET", list, &[cookie, ("Origin", origin)], b"").status, 403, "{origin}");
    }
    assert_eq!(
        server.raw("PUT", "/api/v1/projects/x/theme", &[cookie], b"").error(),
        (403, "ORIGIN_DENIED".into())
    );
    assert_eq!(server.raw("GET", "/", &[], b"").status, 401);
    let login = server.raw("GET", &format!("/?key={TOKEN}"), &[], b"");
    assert_eq!(login.status, 303);
    assert!(login.header("set-cookie").unwrap().ends_with("HttpOnly; SameSite=Strict"));
    let health = server.raw("GET", "/health", &[], b"");
    assert_eq!(health.status, 200);
    assert!(health.header("access-control-allow-origin").is_none());
    for path in ["/assets/..%2f..%2fCargo.js", "/assets/.hidden.js", "/api/v1/projects/..%2f..", "/nope"] {
        assert_eq!(server.send("GET", path, &[], b"").status, 404, "{path}");
    }
}

#[test]
fn bad_uploads_fail_cleanly() {
    let data = tempfile::tempdir().unwrap();
    let server = start(data.path());
    for (name, code) in [
        ("bad-traversal.epub", "UNSAFE_ARCHIVE"),
        ("bad-bomb.epub", "ARCHIVE_LIMIT"),
        ("scan-only.pdf", "OCR_REQUIRED"),
        ("bad-drm.epub", "UNSUPPORTED_ENCRYPTED_INPUT"),
    ] {
        let job = server.wait(&server.upload(name, &fixture(name)));
        assert_eq!((&job["state"], &job["error"]["code"]), (&json!("failed"), &json!(code)));
    }
    let huge = vec![b'a'; (50 << 20) + 10];
    assert_eq!(server.upload("huge.txt", &huge).error(), (413, "INPUT_TOO_LARGE".into()));
    let no_file = server.send(
        "POST",
        "/api/v1/imports",
        &[("Content-Type", "multipart/form-data; boundary=B")],
        b"--B--\r\n",
    );
    assert_eq!(no_file.error(), (400, "INVALID_UPLOAD".into()));
    assert_eq!(open_folders(data.path()), 0);
}

#[test]
fn a_running_import_can_be_canceled() {
    let data = tempfile::tempdir().unwrap();
    let server = start(data.path());
    // Large enough that conversion takes a while.
    let slow = "Some *words* with [links](https://example.org/) here.\n\n".repeat(400_000);
    let reply = server.upload("slow.md", slow.as_bytes());
    let id = reply.json()["jobId"].as_str().unwrap().to_owned();
    for _ in 0..2 {
        assert_eq!(server.send("POST", &format!("/api/v1/jobs/{id}/cancel"), &[], b"").status, 202);
    }
    assert_eq!(server.wait(&reply)["state"], "canceled");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(open_folders(data.path()), 0);
}
