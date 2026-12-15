//! Windows IOCP. Anders als bei epoll meldet der Port abgeschlossene
//! Lese- und Schreibaufträge. Puffer bleiben bis zur Benachrichtigung
//! in der Ereignisschleife. Die Sockets werden nicht herausgegeben.
use std::{
    collections::HashMap,
    ffi::c_void,
    io,
    net::{SocketAddr, TcpStream, UdpSocket},
    os::windows::io::{AsRawHandle, AsRawSocket, FromRawHandle, OwnedHandle, RawHandle},
    ptr::{self, NonNull},
    sync::Arc,
    time::{Duration, Instant},
};

#[repr(C)]
#[derive(Default)]
struct Overlapped {
    internal: usize,
    high: usize,
    offset: u32,
    offset_high: u32,
    event: RawHandle,
}
#[repr(C)]
struct Buffer {
    length: u32,
    bytes: *mut u8,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateIoCompletionPort(
        file: RawHandle,
        port: RawHandle,
        key: usize,
        threads: u32,
    ) -> RawHandle;
    fn PostQueuedCompletionStatus(
        port: RawHandle,
        count: u32,
        key: usize,
        operation: *mut Overlapped,
    ) -> i32;
    fn GetQueuedCompletionStatus(
        port: RawHandle,
        count: *mut u32,
        key: *mut usize,
        operation: *mut *mut Overlapped,
        timeout: u32,
    ) -> i32;
    fn CancelIoEx(file: RawHandle, operation: *mut Overlapped) -> i32;
}
#[link(name = "ws2_32")]
unsafe extern "system" {
    fn WSARecv(
        socket: usize,
        buffers: *mut Buffer,
        n: u32,
        used: *mut u32,
        flags: *mut u32,
        op: *mut Overlapped,
        callback: *mut c_void,
    ) -> i32;
    fn WSASend(
        socket: usize,
        buffers: *mut Buffer,
        n: u32,
        used: *mut u32,
        flags: u32,
        op: *mut Overlapped,
        callback: *mut c_void,
    ) -> i32;
    fn WSAGetLastError() -> i32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Token(usize);

enum Socket {
    Tcp(TcpStream),
    Udp(UdpSocket),
}
impl Socket {
    fn raw(&self) -> usize {
        match self {
            Self::Tcp(s) => s.as_raw_socket() as usize,
            Self::Udp(s) => s.as_raw_socket() as usize,
        }
    }
}

struct Pending {
    op: Overlapped,
    flags: u32,
    token: Token,
    reading: bool,
    bytes: Vec<u8>,
}

pub enum Completion {
    Read(Token, Vec<u8>),
    /// Anzahl gesendeter Bytes. Bei kurzen Schreibvorgängen den Rest
    /// vom Aufrufer erneut einreichen lassen.
    Written(Token, usize),
    Failed(Token, io::Error),
    Deadline,
    Cancelled,
}

#[derive(Clone)]
pub struct Cancel(Arc<OwnedHandle>);
impl Cancel {
    pub fn cancel(&self) -> io::Result<()> {
        // SAFETY: Der Port lebt durch Arc, der Nullzeiger kennzeichnet
        // eine eigene Nachricht ohne asynchronen Puffer.
        if unsafe { PostQueuedCompletionStatus(self.0.as_raw_handle(), 0, 0, ptr::null_mut()) } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

pub struct Reactor {
    port: Arc<OwnedHandle>,
    sockets: HashMap<Token, Socket>,
    next: usize,
    // Die Boxen sind ausgeliehen an Winsock. Während der Operation
    // werden nur die Adressen verwaltet, keine Rust-Referenzen gebildet.
    pending: HashMap<usize, NonNull<Pending>>,
    cancelled: bool,
}

impl Reactor {
    pub fn new() -> io::Result<Self> {
        // SAFETY: INVALID_HANDLE_VALUE und ein leerer Zielport erzeugen
        // einen neuen Port. Keine Zeiger auf Benutzerspeicher.
        let raw = unsafe { CreateIoCompletionPort(-1isize as RawHandle, ptr::null_mut(), 0, 1) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: Der neue Handle wird genau einmal übernommen.
        let port = Arc::new(unsafe { OwnedHandle::from_raw_handle(raw) });
        Ok(Self {
            port,
            sockets: HashMap::new(),
            next: 1,
            pending: HashMap::new(),
            cancelled: false,
        })
    }

    pub fn cancellation(&self) -> Cancel {
        Cancel(self.port.clone())
    }

    fn attach(&mut self, socket: Socket) -> io::Result<Token> {
        let id = self.next;
        self.next = id
            .checked_add(1)
            .ok_or_else(|| io::Error::other("Keine freien Socketnummern"))?;
        // SAFETY: Der frisch erzeugte Socket und der Port sind gültig.
        // Der numerische Schlüssel wird nie als Zeiger interpretiert.
        let handle = unsafe {
            CreateIoCompletionPort(socket.raw() as RawHandle, self.port.as_raw_handle(), id, 0)
        };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        self.sockets.insert(Token(id), socket);
        Ok(Token(id))
    }

    /// Die Verbindungsphase ist hier noch synchron und zeitlich begrenzt.
    pub fn connect(&mut self, addr: SocketAddr, timeout: Duration) -> io::Result<Token> {
        if self.cancelled {
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.attach(Socket::Tcp(TcpStream::connect_timeout(&addr, timeout)?))
    }

    pub fn connect_udp(&mut self, local: SocketAddr, remote: SocketAddr) -> io::Result<Token> {
        if self.cancelled {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let socket = UdpSocket::bind(local)?;
        socket.connect(remote)?;
        self.attach(Socket::Udp(socket))
    }

    pub fn read(&mut self, t: Token, len: usize) -> io::Result<()> {
        if !(1..=65536).contains(&len) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.submit(t, vec![0; len], true)
    }

    pub fn write(&mut self, t: Token, data: &[u8]) -> io::Result<()> {
        if !(1..=65536).contains(&data.len()) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.submit(t, data.to_vec(), false)
    }

    fn submit(&mut self, token: Token, mut bytes: Vec<u8>, reading: bool) -> io::Result<()> {
        if self.pending.len() >= 256 {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let socket = self
            .sockets
            .get(&token)
            .ok_or(io::ErrorKind::NotFound)?
            .raw();
        let mut buf = Buffer {
            length: bytes.len() as u32,
            bytes: bytes.as_mut_ptr(),
        };
        let raw = Box::into_raw(Box::new(Pending {
            op: Overlapped::default(),
            flags: 0,
            token,
            reading,
            bytes,
        }));
        // SAFETY: Vor der Übergabe gehört die Box allein diesem Aufruf.
        // Die Adressen der Felder bleiben bis zum Abschluss stabil.
        let (op, flags) = unsafe { (&raw mut (*raw).op, &raw mut (*raw).flags) };
        self.pending.insert(op as usize, NonNull::new(raw).unwrap());
        // SAFETY: Winsock übernimmt die WSABUF-Beschreibung vor der
        // Rückkehr. Die Speicherbereiche für Daten, Flags und OVERLAPPED
        // bleiben bis zum Abholen der Meldung in pending. Keine Callback-API.
        let rc = unsafe {
            if reading {
                WSARecv(
                    socket,
                    &mut buf,
                    1,
                    ptr::null_mut(),
                    flags,
                    op,
                    ptr::null_mut(),
                )
            } else {
                WSASend(socket, &mut buf, 1, ptr::null_mut(), 0, op, ptr::null_mut())
            }
        };
        if rc != 0 {
            // SAFETY: Liest nur den Fehler des aufrufenden Fadens.
            let error = unsafe { WSAGetLastError() };
            if error != 997 {
                self.pending.remove(&(op as usize));
                // SAFETY: Außer WSA_IO_PENDING bewirkt ein Fehler, dass
                // kein Auftrag aussteht. Die Box ist wieder exklusiv.
                unsafe {
                    drop(Box::from_raw(raw));
                }
                return Err(io::Error::from_raw_os_error(error));
            }
        }
        Ok(())
    }

    pub fn remove(&mut self, t: Token) -> io::Result<()> {
        let socket = self.sockets.remove(&t).ok_or(io::ErrorKind::NotFound)?;
        // SAFETY: Gültiger Socket. Null wählt alle Aufträge. Auch nach
        // Abbruch bleiben ihre Puffer bis zur Abschlussmeldung reserviert.
        unsafe {
            CancelIoEx(socket.raw() as RawHandle, ptr::null_mut());
        }
        Ok(())
    }

    fn poll(&mut self, timeout: u32) -> io::Result<Completion> {
        let (mut n, mut id, mut op) = (0, 0, ptr::null_mut());
        // SAFETY: Der Port ist offen und alle drei Ausgaben sind initialisierte,
        // unabhängige lokale Variablen in den von Win32 erwarteten Breiten.
        let ok = unsafe {
            GetQueuedCompletionStatus(self.port.as_raw_handle(), &mut n, &mut id, &mut op, timeout)
        };
        let error = io::Error::last_os_error();
        if op.is_null() {
            if ok != 0 {
                return Ok(Completion::Cancelled);
            }
            if error.raw_os_error() == Some(258) {
                return Ok(Completion::Deadline);
            }
            return Err(error);
        }
        let raw = self
            .pending
            .remove(&(op as usize))
            .ok_or_else(|| io::Error::other("Unbekannter IOCP-Auftrag"))?;
        // SAFETY: Der private Port meldet den Abschluss genau dieses
        // Auftrags. Erst jetzt darf die Box wieder gelesen und freigegeben werden.
        let mut job = unsafe { Box::from_raw(raw.as_ptr()) };
        if job.token.0 != id || n as usize > job.bytes.len() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if ok == 0 {
            return Ok(Completion::Failed(job.token, error));
        }
        if job.reading {
            job.bytes.truncate(n as usize);
            Ok(Completion::Read(job.token, job.bytes))
        } else {
            Ok(Completion::Written(job.token, n as usize))
        }
    }

    pub fn wait(&mut self, deadline: Instant) -> io::Result<Completion> {
        if self.cancelled {
            return Ok(Completion::Cancelled);
        }
        loop {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return Ok(Completion::Deadline);
            };
            let timeout = left
                .as_nanos()
                .div_ceil(1_000_000)
                .min(u128::from(u32::MAX - 1)) as u32;
            match self.poll(timeout)? {
                Completion::Deadline => continue,
                Completion::Cancelled => {
                    self.cancelled = true;
                    self.sockets.clear();
                    return Ok(Completion::Cancelled);
                }
                ready => return Ok(ready),
            }
        }
    }
}

impl Drop for Reactor {
    fn drop(&mut self) {
        self.sockets.clear();
        // closesocket bricht die Aufträge ab, gibt deren Puffer aber nicht
        // sofort frei. Bei einem defekten Port lieber Speicher behalten als
        // Puffer vor der Rückgabe durch den Kernel freigeben.
        while !self.pending.is_empty() {
            if self.poll(u32::MAX).is_err() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, net::TcpListener};
    #[test]
    fn loopback_and_cancel() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut r = Reactor::new().unwrap();
        let t = r
            .connect(listener.local_addr().unwrap(), Duration::from_secs(2))
            .unwrap();
        let (mut peer, _) = listener.accept().unwrap();
        r.read(t, 8).unwrap();
        peer.write_all(b"x").unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        assert!(
            matches!(r.wait(deadline).unwrap(),Completion::Read(id,data) if id==t && data==b"x")
        );
        r.read(t, 8).unwrap();
        r.cancellation().cancel().unwrap();
        assert!(matches!(r.wait(deadline).unwrap(), Completion::Cancelled));
    }
}
