use std::{
    io::{self, Read, Write},
    net::{TcpListener, TcpStream, ToSocketAddrs},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc,
    },
    thread,
    time::Duration,
};

pub const PORT: u16 = 7777;
const READ_TIMEOUT: Duration = Duration::from_millis(100);
const MAX_LINE: usize = 96;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemoteMove {
    pub from_x: u8,
    pub from_y: u8,
    pub to_x: u8,
    pub to_y: u8,
    pub promotion: Option<char>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeerAction {
    Move(RemoteMove),
    NewGame,
    Undo,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Listening,
    Connected,
    Action(PeerAction),
    Disconnected,
    Error(String),
}

enum Outbound {
    Action(PeerAction),
    Close,
}

pub struct Session {
    pub events: Receiver<Event>,
    outgoing: Sender<Outbound>,
    stop: Arc<AtomicBool>,
}

impl Session {
    pub fn host() -> Self {
        Self::start_host(format!("0.0.0.0:{PORT}"))
    }

    fn start_host(address: String) -> Self {
        let (event_tx, events) = mpsc::channel();
        let (outgoing, outgoing_rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);

        thread::spawn(move || {
            let listener = match TcpListener::bind(&address) {
                Ok(listener) => listener,
                Err(error) => {
                    let _ = event_tx.send(Event::Error(format!(
                        "Could not open listener at {address}: {error}"
                    )));
                    return;
                }
            };
            if let Err(error) = listener.set_nonblocking(true) {
                let _ = event_tx.send(Event::Error(format!("Could not start listener: {error}")));
                return;
            }
            let _ = event_tx.send(Event::Listening);

            while !worker_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        if let Err(error) = stream.set_read_timeout(Some(Duration::from_secs(15))) {
                            let _ = event_tx.send(Event::Error(format!(
                                "Could not configure connection: {error}"
                            )));
                            continue;
                        }
                        if let Err(error) = validate_client(&mut stream) {
                            let _ = event_tx.send(Event::Error(format!(
                                "Porthole connection was rejected: {error}"
                            )));
                            continue;
                        }
                        if let Err(error) = stream.write_all(b"WELCOME 1\n") {
                            let _ = event_tx
                                .send(Event::Error(format!("Could not start the match: {error}")));
                            continue;
                        }
                        let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
                        let _ = stream.set_nodelay(true);
                        let _ = event_tx.send(Event::Connected);
                        run_connection(stream, outgoing_rx, event_tx, worker_stop);
                        break;
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(40));
                    }
                    Err(error) => {
                        let _ = event_tx.send(Event::Error(format!("Listener error: {error}")));
                        thread::sleep(Duration::from_millis(250));
                    }
                }
            }
        });

        Self {
            events,
            outgoing,
            stop,
        }
    }

    pub fn join(address: String) -> Self {
        let (event_tx, events) = mpsc::channel();
        let (outgoing, outgoing_rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);

        thread::spawn(move || {
            let stream = match connect_to_host(&address) {
                Ok(stream) => stream,
                Err(error) => {
                    let _ = event_tx.send(Event::Error(format!("Could not connect: {error}")));
                    return;
                }
            };
            let mut stream = stream;
            if let Err(error) = stream.write_all(b"HELLO 1\n") {
                let _ = event_tx.send(Event::Error(format!("Could not contact host: {error}")));
                return;
            }
            if let Err(error) = stream.set_read_timeout(Some(Duration::from_secs(15))) {
                let _ = event_tx.send(Event::Error(format!(
                    "Could not configure connection: {error}"
                )));
                return;
            }
            match read_handshake(&mut stream, b"WELCOME 1\n") {
                Ok(true) => {}
                Ok(false) => {
                    let _ = event_tx.send(Event::Error(
                        "The endpoint is not a compatible Rust Chess host".to_owned(),
                    ));
                    return;
                }
                Err(error) => {
                    let _ = event_tx.send(Event::Error(format!("Host handshake failed: {error}")));
                    return;
                }
            }
            let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
            let _ = stream.set_nodelay(true);
            let _ = event_tx.send(Event::Connected);
            run_connection(stream, outgoing_rx, event_tx, worker_stop);
        });

        Self {
            events,
            outgoing,
            stop,
        }
    }

    pub fn send(&self, action: PeerAction) -> Result<(), String> {
        self.outgoing
            .send(Outbound::Action(action))
            .map_err(|_| "The network connection is closed".to_owned())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.outgoing.send(Outbound::Close);
    }
}

fn connect_to_host(address: &str) -> io::Result<TcpStream> {
    let mut last_error = None;
    for socket in address.to_socket_addrs()? {
        match TcpStream::connect_timeout(&socket, Duration::from_secs(8)) {
            Ok(stream) => return Ok(stream),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error
        .unwrap_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "address did not resolve")))
}

fn validate_client(stream: &mut TcpStream) -> io::Result<()> {
    if read_handshake(stream, b"HELLO 1\n")? {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "incompatible game version",
        ))
    }
}

fn read_handshake(stream: &mut TcpStream, expected: &[u8]) -> io::Result<bool> {
    let mut received = Vec::with_capacity(expected.len());
    while received.len() < expected.len() {
        let mut byte = [0];
        let count = stream.read(&mut byte)?;
        if count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "peer closed during handshake",
            ));
        }
        received.push(byte[0]);
    }
    Ok(received == expected)
}

fn run_connection(
    stream: TcpStream,
    outgoing: Receiver<Outbound>,
    events: Sender<Event>,
    stop: Arc<AtomicBool>,
) {
    let mut reader = match stream.try_clone() {
        Ok(reader) => reader,
        Err(error) => {
            let _ = events.send(Event::Error(format!("Could not read connection: {error}")));
            return;
        }
    };
    let reader_events = events.clone();
    let reader_stop = Arc::clone(&stop);
    let reader_thread = thread::spawn(move || {
        let mut pending = Vec::with_capacity(MAX_LINE);
        let mut chunk = [0u8; 256];
        while !reader_stop.load(Ordering::Relaxed) {
            match reader.read(&mut chunk) {
                Ok(0) => {
                    let _ = reader_events.send(Event::Disconnected);
                    break;
                }
                Ok(count) => {
                    pending.extend_from_slice(&chunk[..count]);
                    while let Some(newline) = pending.iter().position(|byte| *byte == b'\n') {
                        if newline > MAX_LINE {
                            let _ = reader_events
                                .send(Event::Error("Network message was too long".to_owned()));
                            reader_stop.store(true, Ordering::Relaxed);
                            break;
                        }
                        let mut line: Vec<u8> = pending.drain(..=newline).collect();
                        line.pop();
                        if line.last() == Some(&b'\r') {
                            line.pop();
                        }
                        match std::str::from_utf8(&line)
                            .map_err(|_| "message was not UTF-8".to_owned())
                            .and_then(parse_action)
                        {
                            Ok(action) => {
                                if reader_events.send(Event::Action(action)).is_err() {
                                    reader_stop.store(true, Ordering::Relaxed);
                                    break;
                                }
                            }
                            Err(error) => {
                                let _ = reader_events.send(Event::Error(format!(
                                    "Invalid network message: {error}"
                                )));
                            }
                        }
                    }
                    if pending.len() > MAX_LINE {
                        let _ = reader_events
                            .send(Event::Error("Network message was too long".to_owned()));
                        reader_stop.store(true, Ordering::Relaxed);
                        break;
                    }
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) => {}
                Err(error) => {
                    let _ =
                        reader_events.send(Event::Error(format!("Network read failed: {error}")));
                    let _ = reader_events.send(Event::Disconnected);
                    break;
                }
            }
        }
        reader_stop.store(true, Ordering::Relaxed);
    });

    let mut writer = stream;
    while !stop.load(Ordering::Relaxed) {
        match outgoing.recv_timeout(READ_TIMEOUT) {
            Ok(Outbound::Action(action)) => {
                let message = encode_action(action);
                if let Err(error) = writer.write_all(message.as_bytes()) {
                    let _ = events.send(Event::Error(format!("Network write failed: {error}")));
                    break;
                }
            }
            Ok(Outbound::Close) => break,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    stop.store(true, Ordering::Relaxed);
    let _ = writer.shutdown(std::net::Shutdown::Both);
    let _ = reader_thread.join();
}

fn encode_action(action: PeerAction) -> String {
    match action {
        PeerAction::Move(mv) => format!(
            "MOVE {} {} {} {} {}\n",
            mv.from_x,
            mv.from_y,
            mv.to_x,
            mv.to_y,
            mv.promotion.unwrap_or('-')
        ),
        PeerAction::NewGame => "NEW\n".to_owned(),
        PeerAction::Undo => "UNDO\n".to_owned(),
    }
}

fn parse_action(line: &str) -> Result<PeerAction, String> {
    if line == "NEW" {
        return Ok(PeerAction::NewGame);
    }
    if line == "UNDO" {
        return Ok(PeerAction::Undo);
    }
    let parts: Vec<_> = line.split_whitespace().collect();
    if parts.len() != 6 || parts[0] != "MOVE" {
        return Err("unrecognized command".to_owned());
    }
    let mut numbers = [0u8; 4];
    for (index, text) in parts[1..5].iter().enumerate() {
        numbers[index] = text
            .parse()
            .map_err(|_| "invalid square coordinates".to_owned())?;
        if numbers[index] > 7 {
            return Err("square coordinates are out of range".to_owned());
        }
    }
    let promotion = match parts[5] {
        "-" => None,
        "q" | "r" | "b" | "n" => parts[5].chars().next(),
        _ => return Err("invalid promotion piece".to_owned()),
    };
    Ok(PeerAction::Move(RemoteMove {
        from_x: numbers[0],
        from_y: numbers[1],
        to_x: numbers[2],
        to_y: numbers[3],
        promotion,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_message_round_trips() {
        let action = PeerAction::Move(RemoteMove {
            from_x: 4,
            from_y: 1,
            to_x: 4,
            to_y: 3,
            promotion: None,
        });
        assert_eq!(parse_action(encode_action(action).trim()).unwrap(), action);
    }

    #[test]
    fn rejects_out_of_range_coordinates() {
        assert!(parse_action("MOVE 8 1 4 3 -").is_err());
    }

    #[test]
    fn promotion_and_reset_messages_are_supported() {
        let promotion = PeerAction::Move(RemoteMove {
            from_x: 0,
            from_y: 6,
            to_x: 0,
            to_y: 7,
            promotion: Some('q'),
        });
        assert_eq!(
            parse_action(encode_action(promotion).trim()).unwrap(),
            promotion
        );
        assert_eq!(parse_action("NEW").unwrap(), PeerAction::NewGame);
        assert_eq!(parse_action("UNDO").unwrap(), PeerAction::Undo);
    }

    #[test]
    fn host_and_join_exchange_a_game_action() {
        let reservation = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = reservation.local_addr().unwrap().to_string();
        drop(reservation);

        let host = Session::start_host(address.clone());
        assert_eq!(
            host.events.recv_timeout(Duration::from_secs(2)).unwrap(),
            Event::Listening
        );
        let guest = Session::join(address);
        assert_eq!(
            host.events.recv_timeout(Duration::from_secs(2)).unwrap(),
            Event::Connected
        );
        assert_eq!(
            guest.events.recv_timeout(Duration::from_secs(2)).unwrap(),
            Event::Connected
        );

        guest.send(PeerAction::NewGame).unwrap();
        assert_eq!(
            host.events.recv_timeout(Duration::from_secs(2)).unwrap(),
            Event::Action(PeerAction::NewGame)
        );

        let move_action = PeerAction::Move(RemoteMove {
            from_x: 4,
            from_y: 1,
            to_x: 4,
            to_y: 3,
            promotion: None,
        });
        guest.send(move_action).unwrap();
        assert_eq!(
            host.events.recv_timeout(Duration::from_secs(2)).unwrap(),
            Event::Action(move_action)
        );
    }
}
