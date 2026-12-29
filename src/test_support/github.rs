//! A GitHub that answers from a queue.

use serde_json::Value;
use std::cell::RefCell;

/// One canned reply for each query, and what a test noted about the queries.
pub(crate) struct Answers<Query> {
    pub(crate) replies: RefCell<Vec<Result<Value, String>>>,
    pub(crate) seen: RefCell<Vec<Query>>,
}

impl<Query> Answers<Query> {
    pub(crate) fn new(mut replies: Vec<Result<Value, String>>) -> Self {
        replies.reverse();
        Self {
            replies: RefCell::new(replies),
            seen: RefCell::new(vec![]),
        }
    }
}
