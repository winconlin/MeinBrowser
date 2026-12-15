use super::*;
pub(super) const INET6: c_int = 10;
pub(super) const IN_PROGRESS: c_int = 115;
const CLOEXEC: c_int = 0x80000;
const NONBLOCK: c_int = 0x800;
// Linux UAPI sys/epoll.h verwendet auf x86-64 eine gepackte Struktur.
#[repr(C)]
#[cfg_attr(target_arch = "x86_64", repr(packed))]
struct Event {
    flags: u32,
    id: u64,
}

unsafe extern "C" {
    fn epoll_create1(flags: c_int) -> c_int;
    fn epoll_ctl(ep: c_int, op: c_int, fd: c_int, event: *mut Event) -> c_int;
    fn epoll_wait(ep: c_int, events: *mut Event, count: c_int, timeout: c_int) -> c_int;
}
pub(super) fn register(ep: &OwnedFd, op: c_int, fd: c_int, id: u64, flags: u32) -> io::Result<()> {
    let mut event = Event { flags, id };
    // SAFETY: ep und fd bleiben während des Aufrufs offen. Der Kernel
    // kopiert das Ereignis und erhält nur eine Nummer, keinen Rust-Zeiger.
    if unsafe { epoll_ctl(ep.as_raw_fd(), op, fd, &mut event) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(super) fn create() -> io::Result<OwnedFd> {
    // SAFETY: epoll_create1 nimmt nur eine ganzzahlige Optionsmaske.
    owned(unsafe { epoll_create1(CLOEXEC) })
}
pub(super) fn tcp(family: c_int) -> io::Result<OwnedFd> {
    // SAFETY: Nur ganzzahlige Argumente für AF_INET/AF_INET6, SOCK_STREAM.
    owned(unsafe { socket(family, 1 | NONBLOCK | CLOEXEC, 0) })
}
pub(super) fn poll(ep: &OwnedFd, ms: c_int) -> (c_int, u64, u32) {
    let mut event = Event { flags: 0, id: 0 };
    // SAFETY: event ist ein beschreibbarer Puffer für genau einen
    // epoll_event. Die Instanz bleibt bis zur Rückkehr im Besitz von self.
    let count = unsafe { epoll_wait(ep.as_raw_fd(), &mut event, 1, ms) };
    (count, event.id, event.flags)
}
