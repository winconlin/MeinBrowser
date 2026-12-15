//! Darwin, sys/event.h. kevent64_s trägt die vollständige Token-Nummer.
use super::*;
pub(super) const INET6: c_int = 30;
pub(super) const IN_PROGRESS: c_int = 36;
const EV_ADD: u16 = 1;
const EV_DELETE: u16 = 2;
const EV_ONESHOT: u16 = 16;
const READ: i16 = -1;
const WRITE: i16 = -2;

#[derive(Default)]
#[repr(C)]
struct Event {
    ident: u64,
    filter: i16,
    flags: u16,
    fflags: u32,
    data: i64,
    udata: u64,
    ext: [u64; 2],
}
#[repr(C)]
struct Timespec {
    sec: i64,
    nsec: i64,
}
unsafe extern "C" {
    fn kqueue() -> c_int;
    fn kevent64(
        kq: c_int,
        changes: *const Event,
        nchanges: c_int,
        events: *mut Event,
        nevents: c_int,
        flags: u32,
        timeout: *const Timespec,
    ) -> c_int;
    fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
}

fn close_on_exec(fd: &OwnedFd) -> io::Result<()> {
    // SAFETY: Offener Deskriptor und das für F_SETFD vorgeschriebene
    // ganzzahlige dritte Argument FD_CLOEXEC.
    if unsafe { fcntl(fd.as_raw_fd(), 2, 1 as c_int) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
pub(super) fn create() -> io::Result<OwnedFd> {
    // SAFETY: kqueue hat keine Argumente und liefert einen neuen Deskriptor.
    let fd = owned(unsafe { kqueue() })?;
    close_on_exec(&fd)?;
    Ok(fd)
}
pub(super) fn tcp(family: c_int) -> io::Result<OwnedFd> {
    // SAFETY: Nur ganzzahlige Argumente für AF_INET/AF_INET6, SOCK_STREAM.
    let fd = owned(unsafe { socket(family, 1, 0) })?;
    close_on_exec(&fd)?;
    let socket = TcpStream::from(fd);
    socket.set_nonblocking(true)?;
    Ok(socket.into())
}

fn change(ep: &OwnedFd, fd: c_int, id: u64, filter: i16, flags: u16) -> io::Result<()> {
    let change = Event {
        ident: fd as u64,
        filter,
        flags,
        udata: id,
        ..Event::default()
    };
    // SAFETY: Der Kernel liest genau einen gültigen Eintrag und erhält
    // keinen Ausgabepuffer. Die Token-Nummer ist kein Zeiger.
    if unsafe {
        kevent64(
            ep.as_raw_fd(),
            &change,
            1,
            std::ptr::null_mut(),
            0,
            0,
            std::ptr::null(),
        )
    } < 0
    {
        let error = io::Error::last_os_error();
        if flags != EV_DELETE || error.kind() != io::ErrorKind::NotFound {
            return Err(error);
        }
    }
    Ok(())
}

pub(super) fn register(ep: &OwnedFd, op: c_int, fd: c_int, id: u64, flags: u32) -> io::Result<()> {
    for (bit, filter) in [(IN, READ), (OUT, WRITE)] {
        if flags & bit != 0 {
            let mode = if flags & ONESHOT != 0 {
                EV_ADD | EV_ONESHOT
            } else {
                EV_ADD
            };
            change(ep, fd, id, filter, mode)?;
        } else if op != ADD {
            change(ep, fd, id, filter, EV_DELETE)?;
        }
    }
    Ok(())
}

pub(super) fn poll(ep: &OwnedFd, ms: c_int) -> (c_int, u64, u32) {
    let timeout = Timespec {
        sec: i64::from(ms / 1000),
        nsec: i64::from(ms % 1000) * 1_000_000,
    };
    let mut event = Event::default();
    // SAFETY: Keine Änderungsliste, ein beschreibbares Ereignis und ein
    // initialisierter relativer Timeout für die Dauer des Aufrufs.
    let n = unsafe {
        kevent64(
            ep.as_raw_fd(),
            std::ptr::null(),
            0,
            &mut event,
            1,
            0,
            &timeout,
        )
    };
    if n <= 0 {
        return (n, 0, 0);
    }
    // Die Gegenrichtung ist ein eigener Filter. Entfernen, damit Both
    // insgesamt nur eine Benachrichtigung liefert.
    let mut flags = if event.filter == READ { IN } else { OUT };
    if event.flags & 0xc000 != 0 {
        flags |= 16;
    }
    if event.udata != 0 {
        let other = if event.filter == READ { WRITE } else { READ };
        if change(ep, event.ident as c_int, event.udata, other, EV_DELETE).is_err() {
            return (-1, 0, 0);
        }
    }
    (n, event.udata, flags)
}
