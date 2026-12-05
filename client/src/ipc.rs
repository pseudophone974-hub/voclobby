//! Transport IPC local de Discord (named pipe `\\.\pipe\discord-ipc-N` sous Windows).
//!
//! Format d'une trame : [op: u32 LE][longueur: u32 LE][JSON UTF-8].
//! Opcodes : 0 handshake, 1 trame, 2 fermeture, 3 ping, 4 pong.
//!
//! Sous Windows, on ne lit JAMAIS en bloquant : un ReadFile bloquant sur un pipe synchrone
//! bloquerait aussi toute écriture sur le même handle. On interroge donc `PeekNamedPipe`
//! et on ne lit que ce qui est déjà disponible. Tout se passe dans un seul thread.

use serde_json::Value;
use std::io::{self, Read, Write};

#[cfg(windows)]
use std::fs::{File, OpenOptions};
#[cfg(unix)]
use std::os::unix::net::UnixStream;

pub struct Ipc {
    #[cfg(windows)]
    inner: File,
    #[cfg(unix)]
    inner: UnixStream,
    buf: Vec<u8>,
}

impl Ipc {
    #[cfg(windows)]
    pub fn connect() -> io::Result<Self> {
        for i in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{i}");
            if let Ok(f) = OpenOptions::new().read(true).write(true).open(&path) {
                return Ok(Self {
                    inner: f,
                    buf: Vec::new(),
                });
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "Discord n'est pas lance",
        ))
    }

    #[cfg(unix)]
    pub fn connect() -> io::Result<Self> {
        let mut dirs: Vec<String> = Vec::new();
        for var in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
            if let Ok(v) = std::env::var(var) {
                dirs.push(v);
            }
        }
        dirs.push("/tmp".into());
        for dir in dirs {
            for i in 0..10 {
                let path = format!("{dir}/discord-ipc-{i}");
                if let Ok(s) = UnixStream::connect(&path) {
                    return Ok(Self {
                        inner: s,
                        buf: Vec::new(),
                    });
                }
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "Discord n'est pas lance",
        ))
    }

    pub fn send(&mut self, op: u32, value: &Value) -> io::Result<()> {
        let payload = serde_json::to_vec(value)?;
        let mut frame = Vec::with_capacity(8 + payload.len());
        frame.extend_from_slice(&op.to_le_bytes());
        frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        frame.extend_from_slice(&payload);
        self.inner.write_all(&frame)?;
        self.inner.flush()
    }

    /// Ajoute à `buf` les octets déjà disponibles, sans jamais bloquer.
    #[cfg(windows)]
    fn fill(&mut self) -> io::Result<()> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::Pipes::PeekNamedPipe;

        let mut avail: u32 = 0;
        let ok = unsafe {
            PeekNamedPipe(
                self.inner.as_raw_handle() as _,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut avail,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "le pipe Discord est ferme",
            ));
        }
        if avail > 0 {
            let mut tmp = vec![0u8; avail.min(65536) as usize];
            let n = self.inner.read(&mut tmp)?;
            self.buf.extend_from_slice(&tmp[..n]);
        }
        Ok(())
    }

    #[cfg(unix)]
    fn fill(&mut self) -> io::Result<()> {
        self.inner.set_nonblocking(true)?;
        let mut tmp = [0u8; 4096];
        let res = self.inner.read(&mut tmp);
        self.inner.set_nonblocking(false)?;
        match res {
            Ok(0) => Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "le socket Discord est ferme",
            )),
            Ok(n) => {
                self.buf.extend_from_slice(&tmp[..n]);
                Ok(())
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Retourne une trame complète si disponible, sinon `None` (non bloquant).
    pub fn poll(&mut self) -> io::Result<Option<(u32, Value)>> {
        self.fill()?;
        if self.buf.len() < 8 {
            return Ok(None);
        }
        let op = u32::from_le_bytes([self.buf[0], self.buf[1], self.buf[2], self.buf[3]]);
        let len = u32::from_le_bytes([self.buf[4], self.buf[5], self.buf[6], self.buf[7]]) as usize;
        if self.buf.len() < 8 + len {
            return Ok(None);
        }
        let value: Value = serde_json::from_slice(&self.buf[8..8 + len]).unwrap_or(Value::Null);
        self.buf.drain(..8 + len);
        Ok(Some((op, value)))
    }
}
