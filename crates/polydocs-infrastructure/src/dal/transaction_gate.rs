use std::{
    collections::HashMap,
    sync::{Arc, Mutex as StdMutex, OnceLock, Weak},
};

use rusqlite::Connection;
use tokio::sync::Mutex;

static TRANSACTION_GATES: OnceLock<StdMutex<HashMap<usize, Weak<Mutex<()>>>>> = OnceLock::new();

pub(super) fn transaction_gate(connection: &Arc<Mutex<Connection>>) -> Arc<Mutex<()>> {
    let key = Arc::as_ptr(connection) as usize;
    let gates = TRANSACTION_GATES.get_or_init(|| StdMutex::new(HashMap::new()));
    let mut gates = gates.lock().expect("transaction gates");
    if let Some(gate) = gates.get(&key).and_then(Weak::upgrade) {
        return gate;
    }
    let gate = Arc::new(Mutex::new(()));
    gates.insert(key, Arc::downgrade(&gate));
    gate
}
