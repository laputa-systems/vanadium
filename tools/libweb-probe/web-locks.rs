
use crate::html::storage::host::{self, Operation};

fn host_request(client: host::Client, entry: &Entry, conditional: bool, steal: bool) -> RequestOutcome {
    let Ok(number) = u32::try_from(entry.id) else { return RequestOutcome::Refused };
    let action = match (entry.mode, conditional, steal) {
        (LockMode::Shared, false, false) => Operation::LockShared,
        (LockMode::Shared, true, false) => Operation::TryShared,
        (LockMode::Exclusive, false, false) => Operation::LockExclusive,
        (LockMode::Exclusive, true, false) => Operation::TryExclusive,
        (LockMode::Exclusive, false, true) => Operation::LockSteal,
        _ => return RequestOutcome::Refused,
    };
    match client.web_lock(action, number, Some(&entry.name), Some(&entry.client_id)) {
        Some(true) => RequestOutcome::Enqueued,
        Some(false) => RequestOutcome::NotGrantable,
        None => RequestOutcome::Refused,
    }
}

fn host_release(client: host::Client, id: EntryId) {
    if let Ok(number) = u32::try_from(id) {
        let _ = client.web_lock(Operation::LockRelease, number, None, None);
    }
}

fn host_snapshot(client: host::Client) -> Option<(Vec<LockInfo>, Vec<LockInfo>)> {
    let snapshot = client.lock_snapshot()?;
    let units = snapshot.to_utf16();
    let mut data: &[u16] = &units;
    let mut held = Vec::new();
    let mut pending = Vec::new();
    while !data.is_empty() {
        let &[state, shared, name_len, client_len, ref tail @ ..] = data else { return None };
        let list = match state {
            0 => &mut pending,
            1 => &mut held,
            _ => return None,
        };
        let mode = match shared {
            0 => LockMode::Exclusive,
            1 => LockMode::Shared,
            _ => return None,
        };
        let (name, rest) = tail.split_at_checked(usize::from(name_len))?;
        let (label, rest) = rest.split_at_checked(usize::from(client_len))?;
        list.push(LockInfo {
            name: Some(Utf16String::from_utf16(name)),
            mode: Some(mode),
            client_id: Some(Utf16String::from_utf16(label)),
        });
        data = rest;
    }
    Some((held, pending))
}

// SAFETY: the embedded bridge is the only provider of this symbol. Its caller
// holds the open document's execution context on the page VM thread.
#[unsafe(no_mangle)]
extern "C" fn lb_dispatch_lock_notice(number: u32, stolen: bool) -> bool {
    use crate::web_locks::agent;
    if number == 0 || host::client().is_none() || !agent::has_agent_id() {
        return false;
    }
    let id = EntryId::from(number);
    let notice = if stolen { Notice::Steal(id) } else { Notice::Grant(id) };
    let agent = agent::agent_id();
    lock().notify(agent, notice, Some(agent));
    agent::act_on_notices(libjs_rust::api::Vm::of_this_thread());
    true
}
