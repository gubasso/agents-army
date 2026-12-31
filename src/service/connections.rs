//! The open connections of each soldier.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::domain::soldier::SoldierId;

/// The most open connections of one soldier.
pub const MOST: usize = 32;

#[derive(Clone, Debug, Default)]
pub struct Connections(Rc<RefCell<BTreeMap<SoldierId, usize>>>);

/// One connection, as long as it lives.
pub struct Held {
    all: Connections,
    of: SoldierId,
}

impl Connections {
    /// Count a new connection, or give `None` where its soldier holds the most.
    pub fn hold(&self, of: &SoldierId) -> Option<Held> {
        let mut all = self.0.borrow_mut();
        let count = all.entry(of.clone()).or_default();
        if *count >= MOST {
            return None;
        }
        *count += 1;
        Some(Held {
            all: self.clone(),
            of: of.clone(),
        })
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut all = self.all.0.borrow_mut();
        if let Some(count) = all.get_mut(&self.of) {
            *count -= 1;
            if *count == 0 {
                all.remove(&self.of);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES service:soldier-has-a-fixed-list
    #[test]
    fn a_soldier_holds_only_its_own_connections() {
        let all = Connections::default();
        let (one, two) = (SoldierId("1".to_owned()), SoldierId("2".to_owned()));
        let mut held: Vec<Held> = (0..MOST).filter_map(|_| all.hold(&one)).collect();
        assert_eq!(held.len(), MOST);
        assert!(all.hold(&one).is_none());
        assert!(all.hold(&two).is_some());
        assert!(held.pop().is_some());
        assert!(all.hold(&one).is_some());
        drop(held);
        assert!(all.0.borrow().is_empty());
    }
}
