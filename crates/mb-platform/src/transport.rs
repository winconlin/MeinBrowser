//! Je Austausch eine Ereignisschleife mit absoluter Frist. Die aufrufende
//! Seite gehört auf den I/O-Faden, niemals auf den Fensterfaden.
use crate::network::{Reactor, Token};
use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Instant,
};

pub struct Transport {
    reactor: Reactor,
    token: Token,
    deadline: Instant,
    datagram: bool,
}
fn local(peer: SocketAddr) -> SocketAddr {
    SocketAddr::new(
        if peer.is_ipv4() {
            IpAddr::V4(Ipv4Addr::UNSPECIFIED)
        } else {
            IpAddr::V6(Ipv6Addr::UNSPECIFIED)
        },
        0,
    )
}

impl Transport {
    pub fn set_deadline(&mut self, deadline: Instant) {
        self.deadline = deadline;
    }
    pub fn write_all(&mut self, mut data: &[u8]) -> io::Result<()> {
        while !data.is_empty() {
            let n = self.write(data)?;
            if n == 0 || self.datagram && n != data.len() {
                return Err(io::ErrorKind::WriteZero.into());
            }
            data = &data[n..];
        }
        Ok(())
    }
    pub fn read_exact(&mut self, mut out: &mut [u8]) -> io::Result<()> {
        if self.datagram {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        while !out.is_empty() {
            let n = self.read(out)?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            out = &mut out[n..];
        }
        Ok(())
    }
}

#[cfg(unix)]
mod unix {
    use super::*;
    use crate::network::{Interest, Ready, Socket};
    use std::io::{Read, Write};

    impl Transport {
        pub fn connect(peer: SocketAddr, deadline: Instant, datagram: bool) -> io::Result<Self> {
            if Instant::now() >= deadline {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let mut reactor = Reactor::new()?;
            let token = if datagram {
                let id = reactor.bind_udp(local(peer))?;
                let Socket::Udp(s) = reactor.get(id)? else {
                    unreachable!()
                };
                s.connect(peer)?;
                id
            } else {
                reactor.connect(peer)?
            };
            let mut this = Self {
                reactor,
                token,
                deadline,
                datagram,
            };
            if !datagram {
                this.wait()?;
                let Socket::Tcp(s) = this.reactor.get(token)? else {
                    unreachable!()
                };
                if let Some(e) = s.take_error()? {
                    return Err(e);
                }
            }
            Ok(this)
        }
        fn wait(&mut self) -> io::Result<()> {
            match self.reactor.wait(self.deadline)? {
                Ready::Socket { token, .. } if token == self.token => Ok(()),
                Ready::Deadline => Err(io::ErrorKind::TimedOut.into()),
                _ => Err(io::ErrorKind::Interrupted.into()),
            }
        }
        fn perform(
            &mut self,
            interest: Interest,
            mut op: impl FnMut(&Socket) -> io::Result<usize>,
        ) -> io::Result<usize> {
            loop {
                if Instant::now() >= self.deadline {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                match op(self.reactor.get(self.token)?) {
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        self.reactor.rearm(self.token, interest)?;
                        self.wait()?;
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    result => return result,
                }
            }
        }
        pub fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            self.perform(Interest::Read, |s| match s {
                Socket::Tcp(t) => (&*t).read(out),
                Socket::Udp(u) => u.recv(out),
            })
        }
        pub(super) fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.perform(Interest::Write, |s| match s {
                Socket::Tcp(t) => (&*t).write(data),
                Socket::Udp(u) => u.send(data),
            })
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use crate::network::Completion;
    impl Transport {
        pub fn connect(peer: SocketAddr, deadline: Instant, datagram: bool) -> io::Result<Self> {
            let mut reactor = Reactor::new()?;
            let time = deadline
                .checked_duration_since(Instant::now())
                .ok_or(io::ErrorKind::TimedOut)?;
            let token = if datagram {
                reactor.connect_udp(local(peer), peer)?
            } else {
                reactor.connect(peer, time)?
            };
            Ok(Self {
                reactor,
                token,
                deadline,
                datagram,
            })
        }
        fn completion(&mut self) -> io::Result<Completion> {
            match self.reactor.wait(self.deadline)? {
                Completion::Deadline => Err(io::ErrorKind::TimedOut.into()),
                Completion::Failed(_, error) => Err(error),
                Completion::Cancelled => Err(io::ErrorKind::Interrupted.into()),
                other => Ok(other),
            }
        }
        pub fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            if out.is_empty() {
                return Ok(0);
            }
            self.reactor.read(self.token, out.len().min(65536))?;
            let Completion::Read(_, data) = self.completion()? else {
                return Err(io::ErrorKind::InvalidData.into());
            };
            let n = data.len();
            out.get_mut(..n)
                .ok_or(io::ErrorKind::InvalidData)?
                .copy_from_slice(&data);
            Ok(n)
        }
        pub(super) fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.reactor
                .write(self.token, &data[..data.len().min(65536)])?;
            let Completion::Written(_, n) = self.completion()? else {
                return Err(io::ErrorKind::InvalidData.into());
            };
            Ok(n)
        }
    }
}
