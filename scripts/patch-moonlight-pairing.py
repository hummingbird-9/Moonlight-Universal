#!/usr/bin/env python3
"""Patch the pinned moonlight-common-rust checkout for Sunshine's EOF-delimited pairing reply.

The pinned dependency revision currently treats an HTTP response without Content-Length
as an empty body. Sunshine legitimately terminates this response by closing the
connection. This patch waits for EOF before parsing that body.
"""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
MANIFEST = ROOT / "Cargo.toml"
SOURCE_PREFIX = "git+https://github.com/MrCreativ3001/moonlight-common-rust"


def run_metadata() -> dict:
    command = [
        "cargo",
        "metadata",
        "--format-version",
        "1",
        "--locked",
        "--manifest-path",
        str(MANIFEST),
    ]
    try:
        result = subprocess.run(
            command,
            cwd=ROOT,
            check=True,
            capture_output=True,
            text=True,
        )
    except FileNotFoundError:
        raise SystemExit("error: cargo was not found; install Rust/Cargo first.")
    except subprocess.CalledProcessError as error:
        sys.stderr.write(error.stderr or error.stdout)
        raise SystemExit("error: Cargo could not resolve the locked dependencies.")
    return json.loads(result.stdout)


def replace_once(text: str, old: str, new: str, label: str) -> str:
    if new in text:
        return text
    count = text.count(old)
    if count != 1:
        raise RuntimeError(
            f"could not safely patch {label}: expected one original match, found {count}"
        )
    return text.replace(old, new, 1)


def patch_rustls(crate: Path) -> bool:
    path = crate / "src/http/client/rustls.rs"
    text = path.read_text()

    if "fn deserialize_response(buffer: &[u8], eof: bool)" in text:
        if "pub fn handle_eof(&mut self)" not in text:
            raise RuntimeError("rustls.rs has a partial EOF patch; inspect it manually")
        return False

    text = replace_once(
        text,
        "fn deserialize_response(buffer: &[u8]) -> Result<Option<Response<Bytes>>, Error> {",
        "fn deserialize_response(buffer: &[u8], eof: bool) -> Result<Option<Response<Bytes>>, Error> {",
        "response parser signature",
    )
    text = replace_once(
        text,
        """    } else {
        &[]
    };

    // Move from httparse::Response into owned Response""",
        """    } else if response
        .code
        .is_some_and(|code| (100..200).contains(&code) || code == 204 || code == 304)
    {
        // These responses never have a body.
        &[]
    } else if eof {
        // Without Content-Length, HTTP/1.1 uses connection close to delimit the body.
        &buffer[headers_len..]
    } else {
        // Wait until the peer closes the connection before parsing the body.
        return Ok(None);
    };

    // Move from httparse::Response into owned Response""",
        "response body framing",
    )
    text = replace_once(
        text,
        """pub struct HttpsClient {
    request_buffer: Vec<u8>,
    response_buffer: Vec<u8>,
    tls: Option<ClientConnection>,
}""",
        """pub struct HttpsClient {
    request_buffer: Vec<u8>,
    response_buffer: Vec<u8>,
    eof: bool,
    tls: Option<ClientConnection>,
}""",
        "HTTP client EOF state",
    )
    text = replace_once(
        text,
        """        Ok(Self {
            request_buffer: serialize_request(request),
            response_buffer: vec![],
            tls,
        })""",
        """        Ok(Self {
            request_buffer: serialize_request(request),
            response_buffer: vec![],
            eof: false,
            tls,
        })""",
        "HTTP client initialization",
    )
    text = replace_once(
        text,
        """    pub fn poll_output(&mut self) -> Result<Option<Response<Bytes>>, Error> {""",
        """    /// Mark the peer's orderly connection close so EOF-delimited bodies can be parsed.
    pub fn handle_eof(&mut self) {
        self.eof = true;
    }

    pub fn poll_output(&mut self) -> Result<Option<Response<Bytes>>, Error> {""",
        "HTTP client EOF handler",
    )
    text = replace_once(
        text,
        "deserialize_response(&self.response_buffer)?",
        "deserialize_response(&self.response_buffer, self.eof)?",
        "response parser call",
    )
    path.write_text(text)
    return True


def patch_tokio(crate: Path) -> bool:
    path = crate / "src/http/client/tokio.rs"
    text = path.read_text()
    if "client.handle_eof();" in text:
        return False
    # There are two identical Ok(0) arms in this select!: one for the
    # TCP reader and one for the writer. Only the reader's EOF completes an
    # EOF-delimited HTTP response.
    reader_marker = "result = reader.read(&mut read_buffer) => {"
    writer_marker = "result = writer.write(&write_buffer[write_range.clone()]),"
    try:
        reader_start = text.index(reader_marker)
        writer_start = text.index(writer_marker, reader_start)
    except ValueError as error:
        raise RuntimeError("could not locate Tokio reader/writer select arms") from error

    reader_arm = text[reader_start:writer_start]
    if "client.handle_eof();" not in reader_arm:
        old_eof = """                    Ok(0) => {
                        break std::io::Error::new("""
        new_eof = """                    Ok(0) => {
                        client.handle_eof();
                        break std::io::Error::new("""
        if reader_arm.count(old_eof) != 1:
            raise RuntimeError(
                "could not safely patch Tokio reader EOF arm: expected one matching branch"
            )
        reader_arm = reader_arm.replace(old_eof, new_eof, 1)
        text = text[:reader_start] + reader_arm + text[writer_start:]
    path.write_text(text)
    return True


def patch_std(crate: Path) -> bool:
    path = crate / "src/http/client/std.rs"
    text = path.read_text()
    if "client.handle_eof();" in text:
        return False
    text = replace_once(
        text,
        """        if len == 0 {
            break 'outer Error::ConnectionFailed;""",
        """        if len == 0 {
            client.handle_eof();
            break 'outer Error::ConnectionFailed;""",
        "blocking TCP EOF handling",
    )
    path.write_text(text)
    return True


def patch_tests(crate: Path) -> bool:
    path = crate / "src/http/client/rustls_tests.rs"
    text = path.read_text()
    if "fn response_without_content_length_waits_for_eof()" in text:
        return False

    text = replace_once(
        text,
        """        deserialize_response("HTTP/1.1 401 Unauthorized\\r\\nContent-Type: text/xml\\r\\nContent-Length: 13\\r\\n\\r\\nhello payloa".as_bytes()),""",
        """        deserialize_response("HTTP/1.1 401 Unauthorized\\r\\nContent-Type: text/xml\\r\\nContent-Length: 13\\r\\n\\r\\nhello payloa".as_bytes(), false),""",
        "incomplete response test",
    )
    text = replace_once(
        text,
        "let response = deserialize_response(response_text)",
        "let response = deserialize_response(response_text, false)",
        "complete response test",
    )
    test = '''
#[test]
fn response_without_content_length_waits_for_eof() {
    let response_text =
        "HTTP/1.1 200 OK\\r\\nContent-Type: text/xml\\r\\n\\r\\n<root/>".as_bytes();

    assert_matches!(deserialize_response(response_text, false), Ok(None));

    let response = deserialize_response(response_text, true)
        .expect("parse EOF-delimited HTTP response")
        .expect("the peer has closed the connection");

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.body(), "<root/>".as_bytes());
}

'''
    marker = "#[test]\nfn http_request_response()"
    text = replace_once(text, marker, test + marker, "EOF-delimited response regression test")
    path.write_text(text)
    return True


def main() -> int:
    metadata = run_metadata()
    packages = [
        package
        for package in metadata.get("packages", [])
        if package.get("name") == "moonlight-common"
        and str(package.get("source", "")).startswith(SOURCE_PREFIX)
    ]
    if len(packages) != 1:
        raise SystemExit(
            "error: expected exactly one git-sourced moonlight-common package from "
            f"{SOURCE_PREFIX}; found {len(packages)}. No files were changed."
        )

    crate = Path(packages[0]["manifest_path"]).resolve().parent
    required = [
        crate / "src/http/client/rustls.rs",
        crate / "src/http/client/tokio.rs",
        crate / "src/http/client/std.rs",
        crate / "src/http/client/rustls_tests.rs",
    ]
    missing = [str(path) for path in required if not path.is_file()]
    if missing:
        raise SystemExit("error: dependency checkout is incomplete: " + ", ".join(missing))

    try:
        changed = [
            patch_rustls(crate),
            patch_tokio(crate),
            patch_std(crate),
            patch_tests(crate),
        ]
    except RuntimeError as error:
        raise SystemExit(f"error: {error}. No build was started.")

    if any(changed):
        print(f"Patched Sunshine pairing response handling in: {crate}")
    else:
        print("Sunshine pairing EOF patch is already applied.")
    print("The patch is local to Cargo's cached dependency checkout.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
