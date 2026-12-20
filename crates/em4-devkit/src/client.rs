//! Client side of the pipe: connect (with retries while the game starts), send a command,
//! read the answer.

use crate::protocol::{Command, PIPE_NAME, Request, Response};
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::time::{Duration, Instant};

pub struct Client {
    reader: BufReader<File>,
    writer: File,
    next_id: u64,
}

impl Client {
    /// Opens the pipe, retrying until `timeout` while it does not exist yet or is busy.
    pub fn connect(timeout: Duration) -> io::Result<Client> {
        let deadline = Instant::now() + timeout;
        loop {
            match OpenOptions::new().read(true).write(true).open(PIPE_NAME) {
                Ok(file) => {
                    let writer = file.try_clone()?;
                    return Ok(Client {
                        reader: BufReader::new(file),
                        writer,
                        next_id: 1,
                    });
                }
                Err(e) if Instant::now() < deadline => {
                    let _ = e;
                    std::thread::sleep(Duration::from_millis(250));
                }
                Err(e) => {
                    return Err(io::Error::new(
                        e.kind(),
                        format!(
                            "cannot open {PIPE_NAME}: {e}. Is the game running with the devkit \
                             switched on (EM4_DEVKIT=1 or scripts\\em4-devkit.ini Enabled=1)?"
                        ),
                    ));
                }
            }
        }
    }

    /// Sends one command and waits for its answer.
    pub fn call(&mut self, command: Command) -> io::Result<Response> {
        let id = self.next_id;
        self.next_id += 1;
        let line = serde_json::to_string(&Request { id, command })?;
        writeln!(self.writer, "{line}")?;
        self.writer.flush()?;
        let mut answer = String::new();
        if self.reader.read_line(&mut answer)? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the game closed the pipe",
            ));
        }
        let response: Response = serde_json::from_str(answer.trim_end())?;
        if response.id != id && response.id != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("answer for request {} instead of {id}", response.id),
            ));
        }
        Ok(response)
    }

    /// Like [`Client::call`], but a failed command becomes an `Err` with the plugin's message.
    pub fn ok(&mut self, command: Command) -> io::Result<serde_json::Value> {
        let r = self.call(command)?;
        if r.ok {
            Ok(r.data)
        } else {
            Err(io::Error::other(
                r.error.unwrap_or_else(|| "request failed".into()),
            ))
        }
    }
}
