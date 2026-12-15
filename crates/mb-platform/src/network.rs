//! Unix-Backend für TCP/UDP. Die Ereignisschleife besitzt die Sockets,
//! andere Fäden können sie über ein lokales Socketpaar aufwecken.
use std::{
    collections::HashMap,
    ffi::{c_int, c_void},
    io::{self, Write},
    net::{SocketAddr, TcpStream, UdpSocket},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    time::Instant,
};

#[cfg(target_os = "linux")]
#[path = "network/linux.rs"]
mod backend;
#[cfg(target_os = "macos")]
#[path = "network/macos.rs"]
mod backend;
use backend::register;

const IN: u32 = 1;
const OUT: u32 = 4;
const ONESHOT: u32 = 1 << 30;
const ADD: c_int = 1;
const REMOVE: c_int = 2;
const MODIFY: c_int = 3;

#[repr(C)]
struct Inet4 {
    #[cfg(target_os = "linux")]
    family: u16,
    #[cfg(target_os = "macos")]
    len: u8,
    #[cfg(target_os = "macos")]
    family: u8,
    port: u16,
    addr: [u8; 4],
    zero: [u8; 8],
}
#[repr(C)]
struct Inet6 {
    #[cfg(target_os = "linux")]
    family: u16,
    #[cfg(target_os = "macos")]
    len: u8,
    #[cfg(target_os = "macos")]
    family: u8,
    port: u16,
    flow: u32,
    addr: [u8; 16],
    scope: u32,
}

unsafe extern "C" {
    fn socket(domain: c_int, kind: c_int, protocol: c_int) -> c_int;
    fn connect(fd: c_int, addr: *const c_void, len: u32) -> c_int;
}

fn owned(fd: c_int) -> io::Result<OwnedFd> {
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: Aufrufer übergeben ausschließlich frisch erzeugte, bisher
    // unverwaltete Deskriptoren aus socket oder der Ereignis-API.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn start_tcp(addr: SocketAddr) -> io::Result<TcpStream> {
    let family = if addr.is_ipv4() { 2 } else { backend::INET6 };
    let fd = backend::tcp(family)?;
    let result = match addr {
        SocketAddr::V4(a) => {
            let raw = Inet4 {
                #[cfg(target_os = "macos")]
                len: 16,
                family: 2,
                port: a.port().to_be(),
                addr: a.ip().octets(),
                zero: [0; 8],
            };
            // SAFETY: Der Socket ist offen. raw hat das Layout von sockaddr_in
            // und bleibt während des Aufrufs lesbar.
            unsafe {
                connect(
                    fd.as_raw_fd(),
                    std::ptr::from_ref(&raw).cast(),
                    size_of::<Inet4>() as u32,
                )
            }
        }
        SocketAddr::V6(a) => {
            let raw = Inet6 {
                #[cfg(target_os = "macos")]
                len: 28,
                family: backend::INET6 as _,
                port: a.port().to_be(),
                flow: a.flowinfo().to_be(),
                addr: a.ip().octets(),
                scope: a.scope_id(),
            };
            // SAFETY: Wie oben mit dem Systemlayout für sockaddr_in6.
            unsafe {
                connect(
                    fd.as_raw_fd(),
                    std::ptr::from_ref(&raw).cast(),
                    size_of::<Inet6>() as u32,
                )
            }
        }
    };
    if result < 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(backend::IN_PROGRESS) {
            return Err(error);
        } // EINPROGRESS
    }
    Ok(TcpStream::from(fd))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Token(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interest {
    Read,
    Write,
    Both,
}
impl Interest {
    fn flags(self) -> u32 {
        match self {
            Self::Read => IN,
            Self::Write => OUT,
            Self::Both => IN | OUT,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ready {
    Socket {
        token: Token,
        readable: bool,
        writable: bool,
        hangup: bool,
    },
    Deadline,
    Cancelled,
}

pub enum Socket {
    Tcp(TcpStream),
    Udp(UdpSocket),
}
impl Socket {
    fn fd(&self) -> c_int {
        match self {
            Self::Tcp(s) => s.as_raw_fd(),
            Self::Udp(s) => s.as_raw_fd(),
        }
    }
}

/// Einmaliger Abbruch der Ereignisschleife, auch aus einem anderen Faden.
pub struct Cancel(UnixStream);
impl Cancel {
    pub fn cancel(&self) -> io::Result<()> {
        match (&self.0).write_all(&[1]) {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(()),
            x => x,
        }
    }
}

pub struct Reactor {
    ep: OwnedFd,
    _wake: UnixStream,
    cancel: Cancel,
    next: u64,
    sockets: HashMap<Token, Socket>,
    cancelled: bool,
}

impl Reactor {
    pub fn new() -> io::Result<Self> {
        let ep = backend::create()?;
        let (wake, writer) = UnixStream::pair()?;
        writer.set_nonblocking(true)?;
        register(&ep, ADD, wake.as_raw_fd(), 0, IN)?;
        Ok(Self {
            ep,
            _wake: wake,
            cancel: Cancel(writer),
            next: 1,
            sockets: HashMap::new(),
            cancelled: false,
        })
    }

    pub fn cancellation(&self) -> io::Result<Cancel> {
        Ok(Cancel(self.cancel.0.try_clone()?))
    }

    fn insert(&mut self, socket: Socket, interest: Interest) -> io::Result<Token> {
        let id = self.next;
        self.next = id
            .checked_add(1)
            .ok_or_else(|| io::Error::other("Keine freien Socketnummern"))?;
        register(&self.ep, ADD, socket.fd(), id, interest.flags() | ONESHOT)?;
        self.sockets.insert(Token(id), socket);
        Ok(Token(id))
    }

    /// Nach Schreibbereitschaft mit TcpStream::take_error den Aufbau prüfen.
    pub fn connect(&mut self, addr: SocketAddr) -> io::Result<Token> {
        if self.cancelled {
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.insert(Socket::Tcp(start_tcp(addr)?), Interest::Write)
    }

    pub fn bind_udp(&mut self, addr: SocketAddr) -> io::Result<Token> {
        if self.cancelled {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let socket = UdpSocket::bind(addr)?;
        socket.set_nonblocking(true)?;
        self.insert(Socket::Udp(socket), Interest::Read)
    }

    pub fn get(&self, token: Token) -> io::Result<&Socket> {
        self.sockets
            .get(&token)
            .ok_or(io::ErrorKind::NotFound.into())
    }
    pub fn remove(&mut self, token: Token) -> io::Result<()> {
        // Explizit abmelden, auch wenn der Aufrufer den Socket dupliziert hat.
        let fd = self.get(token)?.fd();
        register(&self.ep, REMOVE, fd, token.0, 0)?;
        self.sockets.remove(&token);
        Ok(())
    }
    /// Einmalige Benachrichtigung verhindert wiederholtes Aufwachen ohne neue Anforderung.
    pub fn rearm(&self, token: Token, interest: Interest) -> io::Result<()> {
        register(
            &self.ep,
            MODIFY,
            self.get(token)?.fd(),
            token.0,
            interest.flags() | ONESHOT,
        )
    }

    pub fn wait(&mut self, deadline: Instant) -> io::Result<Ready> {
        loop {
            if self.cancelled {
                return Ok(Ready::Cancelled);
            }
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return Ok(Ready::Deadline);
            };
            let ms = left.as_nanos().div_ceil(1_000_000).min(c_int::MAX as u128) as c_int;
            let (count, id, flags) = backend::poll(&self.ep, ms);
            if count < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err);
            }
            if count == 0 {
                continue;
            }
            if id == 0 {
                self.cancelled = true;
                self.sockets.clear();
                return Ok(Ready::Cancelled);
            }
            let token = Token(id);
            return Ok(Ready::Socket {
                token,
                readable: flags & IN != 0,
                writable: flags & OUT != 0,
                hangup: flags & (8 | 16 | 8192) != 0,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Read, net::TcpListener, time::Duration};
    fn wait(r: &mut Reactor) -> Ready {
        r.wait(Instant::now() + Duration::from_secs(2)).unwrap()
    }
    #[test]
    fn loopback_tcp() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut r = Reactor::new().unwrap();
        let t = r.connect(listener.local_addr().unwrap()).unwrap();
        assert!(matches!(wait(&mut r),Ready::Socket{token,writable:true,..} if token==t));
        let Socket::Tcp(client) = r.get(t).unwrap() else {
            panic!()
        };
        assert!(client.take_error().unwrap().is_none());
        let (mut peer, _) = listener.accept().unwrap();
        peer.write_all(b"ok").unwrap();
        r.rearm(t, Interest::Read).unwrap();
        assert!(matches!(wait(&mut r),Ready::Socket{token,readable:true,..} if token==t));
        let Socket::Tcp(client) = r.get(t).unwrap() else {
            panic!()
        };
        let mut data = [0; 2];
        (&*client).read_exact(&mut data).unwrap();
        assert_eq!(&data, b"ok");
        r.remove(t).unwrap();
        assert!(r.get(t).is_err());
    }
    #[test]
    fn datagrams_and_deadlines() {
        let mut r = Reactor::new().unwrap();
        let t = r.bind_udp("127.0.0.1:0".parse().unwrap()).unwrap();
        let Socket::Udp(s) = r.get(t).unwrap() else {
            panic!()
        };
        let addr = s.local_addr().unwrap();
        let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        peer.send_to(b"dns", addr).unwrap();
        assert!(matches!(wait(&mut r),Ready::Socket{token,readable:true,..} if token==t));
        let deadline = Instant::now() + Duration::from_millis(10);
        assert_eq!(r.wait(deadline).unwrap(), Ready::Deadline);
        assert!(Instant::now() >= deadline);
        let Socket::Udp(s) = r.get(t).unwrap() else {
            panic!()
        };
        let mut data = [0; 4];
        assert_eq!(s.recv(&mut data).unwrap(), 3);
        assert_eq!(&data[..3], b"dns");
        let cancel = r.cancellation().unwrap();
        let thread = std::thread::spawn(move || cancel.cancel().unwrap());
        assert_eq!(wait(&mut r), Ready::Cancelled);
        thread.join().unwrap();
        assert!(r.get(t).is_err());
    }
}
