use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};

use super::tcp_frame_len;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const ADDRESS_TIMEOUT: Duration = Duration::from_secs(2);
const READ_TIMEOUT: Duration = Duration::from_millis(20);
const WRITE_TIMEOUT: Duration = Duration::from_secs(1);
pub(crate) const EVENT_QUEUE_SIZE: usize = 64;

#[derive(Debug)]
pub(crate) enum Event {
    Connected,
    Sent(Vec<u8>),
    Frame(Vec<u8>),
    Error(String),
}

/// Owns the channels to a worker that handles connection setup and socket I/O.
#[derive(Debug)]
pub(crate) struct Connection {
    send: SyncSender<Vec<u8>>,
    stop: Arc<AtomicBool>,
    pub(crate) events: Receiver<Event>,
    pub(crate) connected: bool,
}

impl Connection {
    pub(crate) fn open(host: String, port: u16) -> io::Result<Self> {
        let (send, requests) = sync_channel(1);
        let (events, receive) = sync_channel(EVENT_QUEUE_SIZE);
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("modbus-tcp".into())
            .spawn(move || {
                if let Err(err) = run(&host, port, &requests, &events, &worker_stop) {
                    let _ = events.send(Event::Error(format!("{err:#}")));
                }
            })?;
        Ok(Self {
            send,
            stop,
            events: receive,
            connected: false,
        })
    }

    pub(crate) fn send(&self, frame: &[u8]) -> Result<()> {
        self.send
            .try_send(frame.to_vec())
            .context("提交 Modbus TCP 请求失败")
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn connect(host: &str, port: u16, stop: &AtomicBool) -> Result<TcpStream> {
    let addresses = (host, port).to_socket_addrs().context("解析主机地址失败")?;
    let deadline = Instant::now() + CONNECT_TIMEOUT;
    let mut last_error = None;
    for addr in addresses {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() || stop.load(Ordering::Relaxed) {
            break;
        }
        match TcpStream::connect_timeout(&addr, remaining.min(ADDRESS_TIMEOUT)) {
            Ok(stream) => return Ok(stream),
            Err(err) => last_error = Some(err),
        }
    }

    match last_error {
        Some(err) => Err(err).context("连接 Modbus TCP 失败"),
        None => bail!("主机没有可用的 IP 地址"),
    }
}

fn run(
    host: &str,
    port: u16,
    requests: &Receiver<Vec<u8>>,
    events: &SyncSender<Event>,
    stop: &AtomicBool,
) -> Result<()> {
    let mut stream = connect(host, port, stop)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(READ_TIMEOUT))?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
    if events.send(Event::Connected).is_err() {
        return Ok(());
    }

    let mut chunk = [0; 4096];
    let mut buffered = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        match requests.try_recv() {
            Ok(frame) => {
                stream
                    .write_all(&frame)
                    .context("发送 Modbus TCP 请求失败")?;
                if events.send(Event::Sent(frame)).is_err() {
                    return Ok(());
                }
            }
            Err(TryRecvError::Disconnected) => return Ok(()),
            Err(TryRecvError::Empty) => {}
        }

        match stream.read(&mut chunk) {
            Ok(0) => bail!("服务器已关闭连接"),
            Ok(len) => buffered.extend_from_slice(&chunk[..len]),
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            Err(err) => return Err(err).context("读取 Modbus TCP 响应失败"),
        }

        let mut consumed = 0;
        while let Some(len) = tcp_frame_len(&buffered[consumed..]).map_err(|err| anyhow!(err))? {
            let end = consumed + len;
            let Some(frame) = buffered.get(consumed..end) else {
                break;
            };
            if events.send(Event::Frame(frame.to_vec())).is_err() {
                return Ok(());
            }
            consumed = end;
        }
        buffered.drain(..consumed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::{Connection, Duration, Event, Read, Write};

    #[test]
    fn reads_fragmented_and_coalesced_frames_and_reports_disconnect() {
        const WAIT: Duration = Duration::from_secs(3);
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind loopback");
        let port = listener.local_addr().expect("read loopback address").port();
        let client = Connection::open("127.0.0.1".into(), port).expect("start TCP worker");
        assert!(matches!(
            client.events.recv_timeout(WAIT),
            Ok(Event::Connected)
        ));

        let (mut peer, _) = listener.accept().expect("accept Modbus TCP client");
        peer.set_read_timeout(Some(WAIT)).expect("set peer timeout");
        let request = [0, 8, 0, 0, 0, 6, 1, 3, 0, 0, 0, 1];
        client.send(&request).expect("queue request");
        let mut received = [0; 12];
        peer.read_exact(&mut received).expect("read queued request");
        assert_eq!(received, request);
        assert!(
            matches!(client.events.recv_timeout(WAIT), Ok(Event::Sent(frame)) if frame == request)
        );

        let first = [0, 7, 0, 0, 0, 5, 1, 3, 2, 0, 9];
        let second = [0, 8, 0, 0, 0, 5, 1, 3, 2, 0, 10];
        peer.write_all(&first[..5]).expect("write partial header");
        assert!(matches!(
            client.events.recv_timeout(Duration::from_millis(60)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        ));
        peer.write_all(&[&first[5..], &second[..]].concat())
            .expect("write rest of first frame and second frame");
        assert!(
            matches!(client.events.recv_timeout(WAIT), Ok(Event::Frame(frame)) if frame == first)
        );
        assert!(
            matches!(client.events.recv_timeout(WAIT), Ok(Event::Frame(frame)) if frame == second)
        );
        drop(peer);
        assert!(matches!(
            client.events.recv_timeout(WAIT),
            Ok(Event::Error(_))
        ));
    }
}
