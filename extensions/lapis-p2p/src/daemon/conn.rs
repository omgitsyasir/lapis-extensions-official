//! Connecting to the control socket (Unix) or named pipe (Windows).

use std::io::{self, BufRead, Write};

/// One control connection.
pub struct Conn {
    pub reader: Box<dyn BufRead + Send>,
    pub writer: Box<dyn Write + Send>,
}

/// Opens control connections; tests substitute their own.
pub trait Connector: Send + Sync {
    fn connect(&self, address: &str) -> io::Result<Conn>;
}

/// The real socket or pipe.
pub struct SystemConnector;

#[cfg(unix)]
impl Connector for SystemConnector {
    fn connect(&self, address: &str) -> io::Result<Conn> {
        let stream = std::os::unix::net::UnixStream::connect(address)?;
        let writer = stream.try_clone()?;
        Ok(Conn {
            reader: Box::new(io::BufReader::new(stream)),
            writer: Box::new(writer),
        })
    }
}

#[cfg(windows)]
impl Connector for SystemConnector {
    fn connect(&self, address: &str) -> io::Result<Conn> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(address)?;
        let writer = file.try_clone()?;
        Ok(Conn {
            reader: Box::new(io::BufReader::new(file)),
            writer: Box::new(writer),
        })
    }
}
