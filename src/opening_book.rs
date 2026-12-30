use serde_json::Value;
use std::{
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    thread,
    time::{Duration, Instant},
};

const EXPLORER_URL: &str = "https://explorer.lichess.org/masters";
const REQUEST_INTERVAL: Duration = Duration::from_secs(2);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Debug)]
pub struct OpeningNote {
    pub opening: Option<String>,
    pub eco: Option<String>,
    pub games: u64,
    pub common_reply: Option<String>,
    pub common_reply_games: u64,
    pub is_theoretical: bool,
}

#[derive(Clone, Debug)]
pub struct OpeningResponse {
    pub generation: u64,
    pub result: Result<OpeningNote, String>,
}

#[derive(Clone, Debug)]
pub enum OpeningState {
    Idle,
    Loading,
    NotInOpening,
    Ready(OpeningNote),
    Failed(String),
}

struct LookupRequest {
    generation: u64,
    fen: String,
    played_move: String,
}

pub struct OpeningExplorer {
    requests: Sender<LookupRequest>,
    responses: Receiver<OpeningResponse>,
}

impl OpeningExplorer {
    pub fn start() -> Self {
        let (request_tx, request_rx) = mpsc::channel::<LookupRequest>();
        let (response_tx, response_rx) = mpsc::channel::<OpeningResponse>();

        thread::Builder::new()
            .name("opening-explorer".to_owned())
            .spawn(move || {
                let config = ureq::Agent::config_builder()
                    .timeout_global(Some(REQUEST_TIMEOUT))
                    .build();
                let agent: ureq::Agent = config.into();
                let mut last_request: Option<Instant> = None;

                while let Ok(mut request) = request_rx.recv() {
                    while let Ok(newest) = request_rx.try_recv() {
                        request = newest;
                    }
                    if let Some(last_request) = last_request {
                        let wait = REQUEST_INTERVAL.saturating_sub(last_request.elapsed());
                        if !wait.is_zero() {
                            thread::sleep(wait);
                        }
                        while let Ok(newest) = request_rx.try_recv() {
                            request = newest;
                        }
                    }

                    let result = lookup(&agent, &request.fen, &request.played_move);
                    last_request = Some(Instant::now());
                    if response_tx
                        .send(OpeningResponse {
                            generation: request.generation,
                            result,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .expect("opening explorer worker must start");

        Self {
            requests: request_tx,
            responses: response_rx,
        }
    }

    pub fn request(&self, generation: u64, fen: String, played_move: String) -> Result<(), String> {
        self.requests
            .send(LookupRequest {
                generation,
                fen,
                played_move,
            })
            .map_err(|error| format!("opening explorer worker stopped: {error}"))
    }

    pub fn try_response(&self) -> Result<OpeningResponse, TryRecvError> {
        self.responses.try_recv()
    }
}

fn lookup(agent: &ureq::Agent, fen: &str, played_move: &str) -> Result<OpeningNote, String> {
    let url = request_url(fen, played_move);
    let mut response = agent
        .get(&url)
        .header("Accept", "application/json")
        .header("User-Agent", "RustChess/1.3.0 opening-theory lookup")
        .call()
        .map_err(|error| error.to_string())?;
    let data: Value = response
        .body_mut()
        .read_json()
        .map_err(|error| format!("invalid opening explorer response: {error}"))?;

    if !data.is_object() {
        return Err("unexpected opening explorer response: expected an object".to_owned());
    }
    parse_note(&data)
}

fn request_url(fen: &str, played_move: &str) -> String {
    format!(
        "{EXPLORER_URL}?fen={}&play={}&moves=3",
        encode_query_value(fen),
        encode_query_value(played_move)
    )
}

fn required_number(value: &Value, key: &str) -> Result<u64, String> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("opening explorer response is missing numeric `{key}`"))
}

fn parse_note(data: &Value) -> Result<OpeningNote, String> {
    let white = required_number(data, "white")?;
    let draws = required_number(data, "draws")?;
    let black = required_number(data, "black")?;
    let games = white.saturating_add(draws).saturating_add(black);
    let opening_data = data
        .get("opening")
        .ok_or_else(|| "opening explorer response is missing opening metadata".to_owned())?;
    let (opening, eco) = match opening_data {
        Value::Null => (None, None),
        opening => {
            let metadata = opening.as_object().ok_or_else(|| {
                "opening explorer response contains invalid opening metadata".to_owned()
            })?;
            let name = metadata
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| "opening explorer response is missing an opening name".to_owned())?;
            let eco = metadata
                .get("eco")
                .and_then(Value::as_str)
                .ok_or_else(|| "opening explorer response is missing an ECO code".to_owned())?;
            (Some(name.to_owned()), Some(eco.to_owned()))
        }
    };
    let moves = data
        .get("moves")
        .and_then(Value::as_array)
        .ok_or_else(|| "opening explorer response is missing move data".to_owned())?;
    let (common_reply, common_reply_games) = match moves.first() {
        Some(movement) => {
            let san = movement
                .get("san")
                .and_then(Value::as_str)
                .ok_or_else(|| "opening explorer response contains an invalid move".to_owned())?
                .to_owned();
            let games = required_number(movement, "white")?
                .saturating_add(required_number(movement, "draws")?)
                .saturating_add(required_number(movement, "black")?);
            (Some(san), games)
        }
        None => (None, 0),
    };

    Ok(OpeningNote {
        is_theoretical: opening.is_some() || games >= 20,
        opening,
        eco,
        games,
        common_reply,
        common_reply_games,
    })
}

fn encode_query_value(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_values_encode_fen_spaces_and_uci_safely() {
        assert_eq!(
            encode_query_value("rnbqkbnr/8 w KQkq - 0 1"),
            "rnbqkbnr%2F8%20w%20KQkq%20-%200%201"
        );
        assert_eq!(encode_query_value("e2e4"), "e2e4");
        assert_eq!(
            request_url("position", "e2e4"),
            "https://explorer.lichess.org/masters?fen=position&play=e2e4&moves=3"
        );
    }

    #[test]
    fn parses_opening_metadata_and_common_continuation() {
        let data = serde_json::json!({
            "white": 120,
            "draws": 80,
            "black": 100,
            "opening": {"eco": "B20", "name": "Sicilian Defense"},
            "moves": [{"san": "Nf3", "white": 50, "draws": 25, "black": 25}]
        });
        let note = parse_note(&data).unwrap();
        assert_eq!(note.opening.as_deref(), Some("Sicilian Defense"));
        assert_eq!(note.eco.as_deref(), Some("B20"));
        assert_eq!(note.games, 300);
        assert_eq!(note.common_reply.as_deref(), Some("Nf3"));
        assert_eq!(note.common_reply_games, 100);
        assert!(note.is_theoretical);
    }

    #[test]
    fn sparse_unknown_position_is_not_called_theory() {
        let data = serde_json::json!({
            "white": 3,
            "draws": 2,
            "black": 1,
            "opening": null,
            "moves": []
        });
        let note = parse_note(&data).unwrap();
        assert_eq!(note.games, 6);
        assert!(!note.is_theoretical);
    }

    #[test]
    fn malformed_explorer_response_is_an_error_not_an_empty_position() {
        let data = serde_json::json!({"opening": null, "moves": []});
        assert!(parse_note(&data).is_err());
    }
}
