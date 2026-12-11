//! Tests with a fake RTSP server on the loopback interface. No camera, no sleep.
//!
//! The server runs in a thread. Each test joins it. The video is one generated picture that
//! `openh264` encodes.
#![cfg(feature = "h264")]
#![allow(clippy::expect_used, clippy::panic)]

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

use lens_core::config::{Camera, Secret};
use lens_pipeline::fakes::FakeClock;
use lens_pipeline::{FrameSource, SourceError};
use lens_rtsp::fakes::RecordingWaiter;
use lens_rtsp::{Codec, RetryPolicy, RtspSource, probe};
use openh264::encoder::Encoder;
use openh264::formats::YUVBuffer;

const PASSWORD: &str = "pw-for-tests-only";
const WIDTH: usize = 64;
const HEIGHT: usize = 48;

/// What the fake server knows about one request.
struct Request {
    method: String,
    cseq: String,
    has_credentials: bool,
}

/// The answer to one request. `close` ends the connection after the answer.
struct Reply {
    bytes: Vec<u8>,
    close: bool,
}

type Handler = Box<dyn FnMut(&Request) -> Reply + Send>;

fn response(request: &Request, headers: &[&str], body: &str) -> Vec<u8> {
    let mut text = format!("RTSP/1.0 200 OK\r\nCSeq: {}\r\n", request.cseq);
    for header in headers {
        text.push_str(header);
        text.push_str("\r\n");
    }
    let _ = write!(text, "Content-Length: {}\r\n\r\n{body}", body.len());
    text.into_bytes()
}

/// A camera that rejects every request with `401` and a digest challenge.
fn rejecting() -> Handler {
    Box::new(|request| Reply {
        bytes: format!(
            "RTSP/1.0 401 Unauthorized\r\nCSeq: {}\r\n\
             WWW-Authenticate: Digest realm=\"cam\", nonce=\"0123456789abcdef\"\r\n\
             Content-Length: 0\r\n\r\n",
            request.cseq
        )
        .into_bytes(),
        close: false,
    })
}

/// A camera that describes `sdp` and plays `interleaved` bytes after PLAY.
fn streaming(sdp: String, interleaved: Vec<u8>, close: bool) -> Handler {
    Box::new(move |request| match request.method.as_str() {
        "DESCRIBE" => Reply {
            bytes: response(request, &["Content-Type: application/sdp"], &sdp),
            close: false,
        },
        "SETUP" => Reply {
            bytes: response(
                request,
                &[
                    "Session: 1234;timeout=60",
                    "Transport: RTP/AVP/TCP;unicast;interleaved=0-1",
                ],
                "",
            ),
            close: false,
        },
        "PLAY" => {
            let mut bytes = response(request, &["Session: 1234"], "");
            bytes.extend_from_slice(&interleaved);
            Reply { bytes, close }
        }
        _ => Reply {
            bytes: response(request, &[], ""),
            close: false,
        },
    })
}

/// Serve one connection until the client closes it or the handler asks to close.
/// Return the number of requests that carry credentials.
fn serve(stream: TcpStream, handler: &mut Handler) -> usize {
    let mut writer = stream.try_clone().expect("clone stream");
    let mut reader = BufReader::new(stream);
    let mut with_credentials = 0;
    let mut request = Request {
        method: String::new(),
        cseq: String::new(),
        has_credentials: false,
    };
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line).expect("read line") == 0 {
            return with_credentials;
        }
        let lower = line.to_ascii_lowercase();
        if line == "\r\n" {
            with_credentials += usize::from(request.has_credentials);
            let reply = handler(&request);
            writer.write_all(&reply.bytes).expect("write reply");
            request.has_credentials = false;
            if reply.close {
                writer.shutdown(Shutdown::Both).expect("shutdown");
                return with_credentials;
            }
        } else if lower.starts_with("authorization:") {
            request.has_credentials = true;
        } else if let Some(value) = lower.strip_prefix("cseq:") {
            value.trim().clone_into(&mut request.cseq);
        } else if line.contains("RTSP/1.0") {
            line.split(' ')
                .next()
                .unwrap_or_default()
                .clone_into(&mut request.method);
        }
    }
}

/// Start a server. Connection number `n` gets handler number `n`.
fn start_server(handlers: Vec<Handler>) -> (u16, JoinHandle<Vec<usize>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("address").port();
    let handle = thread::spawn(move || {
        handlers
            .into_iter()
            .map(|mut handler| serve(listener.accept().expect("accept").0, &mut handler))
            .collect()
    });
    (port, handle)
}

fn camera(port: u16, with_credentials: bool) -> Camera {
    let url = format!("rtsp://127.0.0.1:{port}/cam");
    let user = with_credentials.then(|| Secret::new("viewer".to_owned()));
    let pass = with_credentials.then(|| Secret::new(PASSWORD.to_owned()));
    Camera::new(&url, user, pass).expect("camera")
}

fn connect(camera: &Camera, waiter: &RecordingWaiter) -> Result<RtspSource, SourceError> {
    RtspSource::connect_with(
        camera,
        RetryPolicy::new(),
        Arc::new(FakeClock::new(7)),
        Box::new(waiter.clone()),
    )
}

/// Split an Annex B stream into NAL units.
fn split_nals(stream: &[u8]) -> Vec<Vec<u8>> {
    let mut starts = Vec::new();
    for i in 0..stream.len().saturating_sub(2) {
        if stream[i..i + 3] == [0, 0, 1] {
            starts.push(i + 3);
        }
    }
    let mut nals = Vec::new();
    for (n, &start) in starts.iter().enumerate() {
        let end = starts.get(n + 1).map_or(stream.len(), |next| next - 3);
        nals.push(stream[start..end].to_vec());
    }
    nals.into_iter()
        .map(|mut nal: Vec<u8>| {
            while nal.last() == Some(&0) {
                nal.pop();
            }
            nal
        })
        .collect()
}

fn base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let value = chunk.iter().enumerate().fold(0u32, |acc, (i, &byte)| {
            acc | u32::from(byte) << (16 - 8 * i)
        });
        for i in 0..=chunk.len() {
            out.push(char::from(TABLE[(value >> (18 - 6 * i) & 63) as usize]));
        }
        out.extend(std::iter::repeat_n('=', 3 - chunk.len()));
    }
    out
}

/// One encoded picture: SDP with the parameter sets, and the interleaved RTP bytes of `count`
/// copies of the key frame.
fn encoded_stream(count: u16) -> (String, Vec<u8>) {
    let yuv = YUVBuffer::from_vec(vec![90; WIDTH * HEIGHT * 3 / 2], WIDTH, HEIGHT);
    let mut encoder = Encoder::new().expect("encoder");
    let nals = split_nals(&encoder.encode(&yuv).expect("encode").to_vec());
    let of_type = |kind: u8| {
        nals.iter()
            .find(|nal| nal[0] & 31 == kind)
            .expect("NAL")
            .clone()
    };
    let sdp = sdp(&format!(
        "H264/90000\r\na=fmtp:96 packetization-mode=1;sprop-parameter-sets={},{}",
        base64(&of_type(7)),
        base64(&of_type(8))
    ));
    let idr = of_type(5);
    let mut bytes = Vec::new();
    for n in 0..count {
        let mut packet = vec![0x80, 0x80 | 0x60];
        packet.extend_from_slice(&n.to_be_bytes());
        packet.extend_from_slice(&(u32::from(n) * 3_600).to_be_bytes());
        packet.extend_from_slice(&[0, 0, 0, 1]);
        packet.extend_from_slice(&idr);
        bytes.extend_from_slice(&[b'$', 0]);
        bytes.extend_from_slice(&u16::try_from(packet.len()).expect("size").to_be_bytes());
        bytes.extend_from_slice(&packet);
    }
    (sdp, bytes)
}

/// An interleaved RTCP sender report on channel 1 for SSRC 1. `retina` gives it as an item that
/// is not a video frame.
fn sender_report() -> Vec<u8> {
    let mut bytes = vec![b'$', 1, 0, 28, 0x80, 200, 0, 6, 0, 0, 0, 1];
    bytes.extend_from_slice(&[0; 20]);
    bytes
}

fn sdp(rtpmap: &str) -> String {
    format!(
        "v=0\r\no=- 0 0 IN IP4 192.0.2.1\r\ns=test\r\nt=0 0\r\nm=video 0 RTP/AVP 96\r\n\
         a=rtpmap:96 {rtpmap}\r\na=framerate:25\r\na=control:track1\r\n"
    )
}

#[test]
fn probe_makes_one_connection_and_one_login_try() {
    let (port, server) = start_server(vec![rejecting()]);
    let error = probe(&camera(port, true)).expect_err("login is rejected");
    assert_eq!(error, SourceError::AuthRejected);
    assert_eq!(server.join().expect("server thread"), vec![1]);
    assert!(!format!("{error} {error:?}").contains(PASSWORD));
}

#[test]
fn connect_stops_after_two_rejected_logins() {
    let (port, server) = start_server(vec![rejecting(), rejecting()]);
    let waiter = RecordingWaiter::new();
    let camera = camera(port, true);
    let error = connect(&camera, &waiter).expect_err("login is rejected");
    assert_eq!(error, SourceError::AuthRejected);
    assert_eq!(server.join().expect("server thread"), vec![1, 1]);
    assert_eq!(waiter.waits(), vec![1_000]);
    assert!(!format!("{error} {error:?} {camera:?}").contains(PASSWORD));
}

#[test]
fn probe_reports_a_refused_connection_as_disconnected() {
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.local_addr().expect("address").port()
    };
    assert_eq!(probe(&camera(port, false)), Err(SourceError::Disconnected));
}

#[test]
fn probe_reads_codec_size_and_rate_from_the_description() {
    let (sdp, _) = encoded_stream(0);
    let (port, server) = start_server(vec![streaming(sdp, Vec::new(), false)]);
    let info = probe(&camera(port, false)).expect("probe");
    assert_eq!(info.codec, Codec::H264);
    assert_eq!((info.width, info.height), (Some(64), Some(48)));
    assert_eq!(info.fps, Some(25.0));
    assert_eq!(server.join().expect("server thread"), vec![0]);
}

#[test]
fn probe_reports_a_camera_without_video_as_a_decode_error() {
    let audio = "v=0\r\no=- 0 0 IN IP4 192.0.2.1\r\ns=test\r\nt=0 0\r\nm=audio 0 RTP/AVP 0\r\n\
                 a=rtpmap:0 PCMU/8000\r\na=control:track1\r\n";
    let (port, server) = start_server(vec![streaming(audio.to_owned(), Vec::new(), false)]);
    assert_eq!(
        probe(&camera(port, false)),
        Err(SourceError::Decode("the camera has no video stream".into()))
    );
    assert_eq!(server.join().expect("server thread"), vec![0]);
}

#[test]
fn source_gives_frames_and_reconnects_after_a_lost_stream() {
    let (sdp, frames) = encoded_stream(1);
    let one = [sender_report(), frames].concat();
    let (_, two) = encoded_stream(2);
    let handlers = vec![
        streaming(sdp.clone(), one, true),
        streaming(sdp, two, false),
    ];
    let (port, server) = start_server(handlers);
    let waiter = RecordingWaiter::new();
    let mut source = connect(&camera(port, false), &waiter).expect("connect");
    for id in 1..=3 {
        let frame = source.next_frame().expect("frame").expect("some frame");
        assert_eq!((frame.id, frame.captured_ms), (id, 7));
        assert_eq!((frame.width, frame.height), (64, 48));
        assert_eq!(frame.rgb.len(), WIDTH * HEIGHT * 3);
    }
    drop(source);
    assert_eq!(server.join().expect("server thread"), vec![0, 0]);
    assert_eq!(waiter.waits(), vec![1_000]);
}

#[test]
fn h265_is_a_decode_error_and_is_not_retried() {
    let h265 = sdp("H265/90000");
    let (port, server) = start_server(vec![
        streaming(h265.clone(), Vec::new(), false),
        streaming(h265, Vec::new(), false),
    ]);
    let waiter = RecordingWaiter::new();
    let error = connect(&camera(port, false), &waiter).expect_err("unsupported");
    assert!(
        matches!(&error, SourceError::Decode(text) if text.contains("H.265")),
        "{error}"
    );
    assert_eq!(waiter.waits(), Vec::<u64>::new());
    let info = probe(&camera(port, false)).expect("probe");
    assert_eq!(info.codec, Codec::H265);
    assert_eq!(server.join().expect("server thread"), vec![0, 0]);
}

#[test]
fn a_set_stop_flag_ends_the_source() {
    let (sdp, frames) = encoded_stream(1);
    let one = [sender_report(), frames].concat();
    let (port, server) = start_server(vec![streaming(sdp, one, false)]);
    let stop = Arc::new(AtomicBool::new(false));
    let mut source =
        RtspSource::connect_until(&camera(port, false), RetryPolicy::new(), Arc::clone(&stop))
            .expect("connect");
    assert!(source.next_frame().expect("frame").is_some());
    stop.store(true, Ordering::Release);
    assert_eq!(source.next_frame(), Ok(None));
    drop(source);
    assert_eq!(server.join().expect("server thread"), vec![0]);
}

#[test]
fn a_set_stop_flag_ends_the_connect_without_a_wait() {
    let (port, server) = start_server(vec![rejecting()]);
    let stop = Arc::new(AtomicBool::new(true));
    let mut source =
        RtspSource::connect_until(&camera(port, false), RetryPolicy::new(), stop).expect("connect");
    assert_eq!(source.next_frame(), Ok(None));
    drop(source);
    // The server has no client. Connect to it once, so that its accept ends.
    drop(TcpStream::connect(("127.0.0.1", port)).expect("client"));
    assert_eq!(server.join().expect("server thread"), vec![0]);
}
