//! SRV record `_minecraft._tcp.<host>` (vanilla's `ServerAddress.getServerAddress`).
//!
//! On PC `hickory` reads the DNS servers from `/etc/resolv.conf`. Android has no such file (DNS goes through
//! `netd`), so there the lookup goes through the system resolver with `android_res_nquery` (Android 10+), which respects the
//! network DNS, private DNS and the VPN. Without it, servers that only exist through SRV (e.g. a SRV-only server with no A record)
//! gave "Can't resolve hostname" and the ones that change host or port through SRV gave "Can't connect to server.".

use hickory_resolver::proto::op::Message;
use hickory_resolver::proto::rr::RData;

/// (target, port) of the first SRV in a raw DNS response, in the order it came (like vanilla, which takes the first).
pub fn srv_from_answer(answer: &[u8]) -> Option<(String, u16)> {
    let msg = Message::from_vec(answer).ok()?;
    msg.answers().iter().find_map(|r| match r.data() {
        Some(RData::SRV(srv)) => {
            let host = srv.target().to_utf8().trim_end_matches('.').to_string();
            (!host.is_empty()).then_some((host, srv.port()))
        }
        _ => None,
    })
}

/// SRV of `name` (already with `_minecraft._tcp.`). `None` when it does not exist or the query fails: then the typed host is used.
pub async fn srv_lookup(name: &str) -> Option<(String, u16)> {
    #[cfg(target_os = "android")]
    {
        let owned = name.to_string();
        match tokio::task::spawn_blocking(move || android::query_srv(&owned)).await {
            Ok(Some(answer)) => return answer.as_deref().and_then(srv_from_answer),
            // Android 8 and 9 do not have `android_res_nquery`: falls back to the public DNS below.
            Ok(None) => {}
            Err(_) => return None,
        }
        let r = hickory_resolver::TokioAsyncResolver::tokio(
            hickory_resolver::config::ResolverConfig::cloudflare(),
            hickory_resolver::config::ResolverOpts::default(),
        );
        return first_srv(r.srv_lookup(name).await.ok()?);
    }
    #[cfg(not(target_os = "android"))]
    {
        let r = hickory_resolver::TokioAsyncResolver::tokio_from_system_conf().ok()?;
        first_srv(r.srv_lookup(name).await.ok()?)
    }
}

fn first_srv(srv: hickory_resolver::lookup::SrvLookup) -> Option<(String, u16)> {
    let rec = srv.iter().next()?;
    Some((rec.target().to_utf8().trim_end_matches('.').to_string(), rec.port()))
}

#[cfg(target_os = "android")]
mod android {
    //! `android/multinetwork.h` (API 29), loaded at run time because the APK supports Android 8 (API 26).
    use std::ffi::{c_char, c_int, CString};
    use std::sync::OnceLock;

    type NQuery = unsafe extern "C" fn(u64, *const c_char, c_int, c_int, u32) -> c_int;
    type NResult = unsafe extern "C" fn(c_int, *mut c_int, *mut u8, usize) -> c_int;
    type Cancel = unsafe extern "C" fn(c_int);

    struct Api {
        query: NQuery,
        result: NResult,
        cancel: Cancel,
    }

    fn api() -> Option<&'static Api> {
        static API: OnceLock<Option<Api>> = OnceLock::new();
        API.get_or_init(|| unsafe {
            let lib = libc::dlopen(c"libandroid.so".as_ptr(), libc::RTLD_NOW);
            if lib.is_null() {
                return None;
            }
            let sym = |n: &std::ffi::CStr| libc::dlsym(lib, n.as_ptr());
            let (q, r, c) = (sym(c"android_res_nquery"), sym(c"android_res_nresult"), sym(c"android_res_cancel"));
            if q.is_null() || r.is_null() || c.is_null() {
                return None;
            }
            Some(Api {
                query: std::mem::transmute::<*mut libc::c_void, NQuery>(q),
                result: std::mem::transmute::<*mut libc::c_void, NResult>(r),
                cancel: std::mem::transmute::<*mut libc::c_void, Cancel>(c),
            })
        })
        .as_ref()
    }

    /// Raw DNS response of the SRV query on the default network. `None`: the system does not have the API (Android 9 or earlier);
    /// `Some(None)`: the query failed (no network, NXDOMAIN, timed out).
    pub fn query_srv(name: &str) -> Option<Option<Vec<u8>>> {
        const NETWORK_UNSPECIFIED: u64 = 0;
        const CLASS_IN: c_int = 1;
        const TYPE_SRV: c_int = 33;
        const TIMEOUT_MS: c_int = 5000;
        let api = api()?;
        let Ok(cname) = CString::new(name) else { return Some(None) };
        Some(unsafe {
            let fd = (api.query)(NETWORK_UNSPECIFIED, cname.as_ptr(), CLASS_IN, TYPE_SRV, 0);
            if fd < 0 {
                return Some(None);
            }
            let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            if libc::poll(&mut pfd, 1, TIMEOUT_MS) <= 0 {
                (api.cancel)(fd);
                return Some(None);
            }
            let mut rcode: c_int = 0;
            let mut buf = vec![0u8; 8192];
            let n = (api.result)(fd, &mut rcode, buf.as_mut_ptr(), buf.len());
            if n <= 0 || rcode != 0 {
                return Some(None);
            }
            buf.truncate(n as usize);
            Some(buf)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real response of a `dig _minecraft._tcp.<host> SRV` query (server with no A record, only SRV).
    fn mush_gay_answer() -> Vec<u8> {
        use hickory_resolver::proto::op::{MessageType, Query};
        use hickory_resolver::proto::rr::rdata::SRV;
        use hickory_resolver::proto::rr::{Name, Record, RecordType};
        let name = Name::from_ascii("_minecraft._tcp.mush.gay.").unwrap();
        let mut m = Message::new();
        m.set_message_type(MessageType::Response);
        m.add_query(Query::query(name.clone(), RecordType::SRV));
        let target = Name::from_ascii("root.br.mush.gay.").unwrap();
        m.add_answer(Record::from_rdata(name, 300, RData::SRV(SRV::new(0, 0, 25565, target))));
        m.to_vec().unwrap()
    }

    #[test]
    fn srv_answer_gives_target_and_port() {
        assert_eq!(srv_from_answer(&mush_gay_answer()), Some(("root.br.mush.gay".to_string(), 25565)));
    }

    #[test]
    fn srv_answer_first_record_wins_and_port_kept() {
        use hickory_resolver::proto::rr::rdata::SRV;
        use hickory_resolver::proto::rr::{Name, Record};
        let name = Name::from_ascii("_minecraft._tcp.exemplo.com.").unwrap();
        let mut m = Message::from_vec(&mush_gay_answer()).unwrap();
        m.take_answers();
        for (host, port) in [("a.exemplo.com.", 25600), ("b.exemplo.com.", 25565)] {
            let t = Name::from_ascii(host).unwrap();
            m.add_answer(Record::from_rdata(name.clone(), 60, RData::SRV(SRV::new(0, 0, port, t))));
        }
        assert_eq!(srv_from_answer(&m.to_vec().unwrap()), Some(("a.exemplo.com".to_string(), 25600)));
    }

    #[test]
    fn srv_answer_rejects_garbage_empty_and_root_target() {
        assert_eq!(srv_from_answer(&[]), None);
        assert_eq!(srv_from_answer(&[0xFF; 7]), None);
        let mut m = Message::from_vec(&mush_gay_answer()).unwrap();
        m.take_answers();
        assert_eq!(srv_from_answer(&m.to_vec().unwrap()), None);
        // Target "." = the domain declares it does not have the service (RFC 2782).
        use hickory_resolver::proto::rr::rdata::SRV;
        use hickory_resolver::proto::rr::{Name, Record};
        let name = Name::from_ascii("_minecraft._tcp.x.com.").unwrap();
        m.add_answer(Record::from_rdata(name, 60, RData::SRV(SRV::new(0, 0, 25565, Name::root()))));
        assert_eq!(srv_from_answer(&m.to_vec().unwrap()), None);
    }
}
