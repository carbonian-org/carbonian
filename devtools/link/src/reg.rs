//! The devices that are up, and the clients that want to hear when one comes or goes.
use crate::dev::{Dev, Info};
use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Registry {
    devs: Mutex<BTreeMap<String, Arc<Dev>>>,
    watchers: Mutex<Vec<Sender<String>>>,
}

impl Registry {
    pub fn new() -> Arc<Registry> {
        Arc::new(Registry::default())
    }

    fn tell(&self, line: String) {
        self.watchers.lock().unwrap().retain(|w| w.send(line.clone()).is_ok());
    }

    /// A device that answered its hello. One with the id of one already up replaces it (the old one is a cable that came back before its thread noticed).
    pub fn add(&self, dev: Arc<Dev>) {
        let info = dev.info.lock().unwrap().clone();
        let old = self.devs.lock().unwrap().insert(info.id.clone(), dev);
        if let Some(o) = old {
            o.mark_gone();
        }
        self.tell(format!("up {}", info.line()));
    }

    /// `dev` is gone: only if it is still the one registered under its id.
    pub fn remove(&self, dev: &Arc<Dev>) {
        let id = dev.id();
        let mut devs = self.devs.lock().unwrap();
        if devs.get(&id).is_some_and(|d| Arc::ptr_eq(d, dev)) {
            devs.remove(&id);
            drop(devs);
            self.tell(format!("down {id}"));
        }
    }

    pub fn list(&self) -> Vec<Info> {
        self.devs.lock().unwrap().values().map(|d| d.info.lock().unwrap().clone()).collect()
    }

    pub fn get(&self, id: &str) -> Option<Arc<Dev>> {
        self.devs.lock().unwrap().get(id).cloned()
    }

    /// The devices now as `up ...`, then `up ...` and `down ID` as they come.
    pub fn watch(&self) -> Receiver<String> {
        let (tx, rx) = channel();
        let devs = self.devs.lock().unwrap(); // held, so no change slips between the first lines and the next
        for d in devs.values() {
            let _ = tx.send(format!("up {}", d.info.lock().unwrap().line()));
        }
        self.watchers.lock().unwrap().push(tx);
        drop(devs);
        rx
    }
}
