//! The call that is answered right now: how the AI hears how far it is, and whether the AI
//! gave it up. There is no other limit on how much one call can do.

use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// How often the AI is told how far a call is.
const EVERY: Duration = Duration::from_secs(1);
/// The method with which an AI gives up a request.
const GIVEN_UP: &str = "notifications/cancelled";

/// The requests that the AI gave up. The thread that reads fills it, because the other
/// one is busy with a call.
#[derive(Clone, Default)]
pub struct GivenUp(Arc<Mutex<Vec<Value>>>);

impl GivenUp {
    /// Takes note if this line gives up a request.
    pub fn notice(&self, line: &str) {
        if !line.contains(GIVEN_UP) {
            return;
        }
        let Ok(message) = serde_json::from_str::<Value>(line) else { return };
        let id = &message["params"]["requestId"];
        if message["method"] == GIVEN_UP && !id.is_null() {
            self.lock().push(id.clone());
        }
    }

    fn has(&self, id: &Value) -> bool {
        self.lock().contains(id)
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Value>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Calls {
    pub given_up: GivenUp,
    /// Sends a message to the AI.
    pub tell: Box<dyn Fn(&Value)>,
    /// The id of the request, and the token under which the AI wants to hear of it.
    now: RefCell<(Value, Value)>,
    /// When the AI was told last, and how far the call was then.
    told: Cell<Option<(Instant, u64)>>,
}

impl Default for Calls {
    /// One that tells nobody.
    fn default() -> Calls {
        Calls::new(|_| {})
    }
}

impl Calls {
    pub fn new(tell: impl Fn(&Value) + 'static) -> Calls {
        let (given_up, now, told) = Default::default();
        Calls { given_up, tell: Box::new(tell), now, told }
    }

    /// Takes note of the request that is answered next.
    pub fn begin(&self, id: &Value, token: &Value) {
        *self.now.borrow_mut() = (id.clone(), token.clone());
        self.told.set(None);
    }

    pub fn is_given_up(&self) -> bool {
        self.given_up.has(&self.now.borrow().0)
    }

    /// Tells how far the call is, now and then. Returns false if the AI gave it up, and
    /// then nothing more is to be done.
    pub fn go_on(&self, done: u64, all: u64, what: &str) -> bool {
        let (_, token) = &*self.now.borrow();
        let is_due = self.told.get().is_none_or(|(at, far)| at.elapsed() >= EVERY && done > far);
        if !token.is_null() && is_due {
            // The first time only starts the clock, so that quick calls stay quiet.
            if self.told.get().is_some() {
                let message = format!("{done} of {all} {what}");
                let params = json!({ "progressToken": token, "progress": done, "total": all,
                    "message": message });
                (self.tell)(&json!({
                    "jsonrpc": "2.0", "method": "notifications/progress", "params": params
                }));
            }
            self.told.set(Some((Instant::now(), done)));
        }
        !self.is_given_up()
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;
    use std::thread::sleep;

    use super::*;

    #[test]
    fn a_long_call_tells_how_far_it_is_and_can_be_given_up() {
        let told = Rc::new(RefCell::new(Vec::new()));
        let heard = told.clone();
        let calls = Calls::new(move |message| heard.borrow_mut().push(message.clone()));
        calls.begin(&json!(7), &json!("t"));
        assert!(calls.go_on(1, 10, "ticks"));
        assert!(told.borrow().is_empty(), "quick calls stay quiet");
        sleep(EVERY);
        assert!(calls.go_on(5, 10, "ticks"));
        let params = told.borrow()[0]["params"].clone();
        let expected = json!({ "progressToken": "t", "progress": 5, "total": 10,
            "message": "5 of 10 ticks" });
        assert_eq!(params, expected);

        calls.given_up.notice(r#"{"method":"notifications/cancelled","params":{"requestId":8}}"#);
        assert!(calls.go_on(6, 10, "ticks"), "another request was given up");
        calls.given_up.notice(r#"{"method":"notifications/cancelled","params":{"requestId":7}}"#);
        assert!(!calls.go_on(7, 10, "ticks"));
    }
}
