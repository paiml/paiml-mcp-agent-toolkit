//! What a test can fail by, through the helpers it calls (GH-2784).
//!
//! Helpers are followed through any number of calls. A helper is a function of the same file, one
//! of any test code of the project, or one that says so by its name (`assert_...`). Other functions
//! are the code under test: that they can panic makes no test out of a call.

use super::{BodyFacts, Call};
use std::collections::{HashMap, HashSet};

/// Can a function fail? The later value wins where both hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Answer {
    CannotFail,
    /// Something that it calls is not in the project, or could be one of several functions.
    NotKnown,
    CanFail,
}

pub(super) struct Function {
    pub file: usize,
    pub name: String,
    /// The type of the `impl` or the name of the trait.
    pub owner: Option<String>,
    pub in_trait: bool,
    pub is_test_code: bool,
    pub facts: BodyFacts,
}

impl Function {
    /// Can `call` in `caller` mean this function, which has the same name?
    fn fits(&self, caller: &Function, call: &Call) -> bool {
        let owner = match call.owner.as_deref() {
            Some("Self") => caller.owner.as_deref(),
            owner => owner,
        };
        match owner {
            Some(_) => self.in_trait || self.owner.as_deref() == owner,
            None => self.owner.is_some() == call.is_method,
        }
    }
}

/// The functions of a project, and what each of them can fail by.
pub(super) struct CallGraph<'a> {
    functions: &'a [Function],
    by_name: HashMap<&'a str, Vec<usize>>,
    names_of_std: &'a HashSet<String>,
    answers: Vec<Answer>,
}

impl<'a> CallGraph<'a> {
    pub(super) fn new(functions: &'a [Function], names_of_std: &'a HashSet<String>) -> Self {
        let mut by_name: HashMap<&str, Vec<usize>> = HashMap::new();
        for (id, function) in functions.iter().enumerate() {
            by_name.entry(&function.name).or_default().push(id);
        }
        let own = |f: &Function| match f.facts.modes.can_fail() {
            true => Answer::CanFail,
            false => Answer::CannotFail,
        };
        let mut graph = Self {
            functions,
            by_name,
            names_of_std,
            answers: functions.iter().map(own).collect(),
        };
        graph.follow_calls();
        graph
    }

    /// Answers only go up, so this ends, with functions that call each other as well.
    fn follow_calls(&mut self) {
        let of = |f: &Function| {
            f.facts
                .calls
                .iter()
                .map(|c| self.candidates(f, c))
                .collect()
        };
        let callees: Vec<Vec<Vec<usize>>> = self.functions.iter().map(of).collect();
        let mut callers = vec![Vec::new(); self.functions.len()];
        for (id, calls) in callees.iter().enumerate() {
            for callee in calls.iter().flatten() {
                callers[*callee].push(id);
            }
        }
        let mut open: Vec<usize> = (0..self.functions.len()).collect();
        while let Some(id) = open.pop() {
            let function = &self.functions[id];
            let calls = function.facts.calls.iter().zip(&callees[id]);
            let answers = calls.map(|(call, callees)| self.answer_of(function, call, callees));
            let answer = answers.max().unwrap_or(Answer::CannotFail);
            if answer > self.answers[id] {
                self.answers[id] = answer;
                open.extend(&callers[id]);
            }
        }
    }

    pub(super) fn answer(&self, id: usize) -> Answer {
        self.answers[id]
    }

    /// The calls of the function that nobody can judge.
    pub(super) fn unknown_calls(&self, id: usize) -> Vec<String> {
        let function = &self.functions[id];
        let unknown = function.facts.calls.iter().filter(|call| {
            let callees = self.candidates(function, call);
            self.answer_of(function, call, &callees) == Answer::NotKnown
        });
        unknown.map(|call| call.name.clone()).collect()
    }

    /// The functions of the project that the call can mean; none if it leaves the project.
    fn candidates(&self, caller: &Function, call: &Call) -> Vec<usize> {
        let named = self.by_name.get(call.name.as_str());
        let named = named.into_iter().flatten().copied();
        let all = named.filter(|id| self.functions[*id].fits(caller, call));
        let (near, far): (Vec<usize>, Vec<usize>) =
            all.partition(|id| self.functions[*id].file == caller.file);
        if near.is_empty() {
            far
        } else {
            near
        }
    }

    /// The answer of a call that means one of `callees`.
    fn answer_of(&self, caller: &Function, call: &Call, callees: &[usize]) -> Answer {
        if callees.is_empty() {
            return self.answer_from_outside(caller, call);
        }
        let answers = callees.iter().map(|id| {
            let callee = &self.functions[*id];
            let is_helper = callee.file == caller.file
                || callee.is_test_code
                || callee.name.starts_with("assert");
            if is_helper {
                self.answers[*id]
            } else {
                Answer::CannotFail
            }
        });
        let (lowest, highest) = (answers.clone().min(), answers.max());
        if lowest == highest {
            lowest.unwrap_or(Answer::NotKnown)
        } else {
            Answer::NotKnown
        }
    }

    /// The methods and types of other crates are countless and few of them check anything: these
    /// say so. Of a function nobody knows, if it is not from `std`.
    fn answer_from_outside(&self, caller: &Function, call: &Call) -> Answer {
        let says_so = ["assert", "expect", "verify"]
            .iter()
            .any(|word| call.name.contains(word));
        let is_std = |name: &String| {
            matches!(name.as_str(), "std" | "core" | "alloc" | "drop")
                || self.names_of_std.contains(name)
        };
        let is_free = !call.is_method && call.owner.is_none();
        let is_variable = caller.facts.variables.contains(&call.name);
        let is_unknown = is_free && !is_variable && !call.root.as_ref().is_some_and(is_std);
        if says_so || is_unknown {
            Answer::NotKnown
        } else {
            Answer::CannotFail
        }
    }
}
