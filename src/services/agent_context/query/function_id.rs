//! Function ids: `file_path::function_name`, with `#L<start_line>` behind it when a
//! file holds several functions of that name.
//!
//! `pmat_get_function` and `pmat_find_similar` took the first function of the name,
//! so in a file with several `new` they answered about the wrong one (GH-2740).

use super::super::function_index::{AgentContextIndex, FunctionEntry};

/// Split the `#L<start_line>` off an id. A JavaScript private method `#L1` is a name.
fn split_line(id: &str) -> (&str, Option<usize>) {
    match id.rsplit_once("#L") {
        Some((rest, line)) if !rest.ends_with("::") => match line.parse() {
            Ok(line) => (rest, Some(line)),
            Err(_) => (id, None),
        },
        _ => (id, None),
    }
}

impl AgentContextIndex {
    fn functions_of(&self, file_path: &str, function_name: &str) -> Vec<usize> {
        self.functions
            .iter()
            .enumerate()
            .filter(|(_, f)| f.function_name == function_name && f.file_path == file_path)
            .map(|(idx, _)| idx)
            .collect()
    }

    /// The id that names this function and no other one.
    pub fn function_id(&self, file_path: &str, function_name: &str, start_line: usize) -> String {
        let mut id = format!("{file_path}::{function_name}");
        if self.functions_of(file_path, function_name).len() > 1 {
            id.push_str(&format!("#L{start_line}"));
        }
        id
    }

    /// The position of the function that an id names.
    ///
    /// # Errors
    /// When the id has no `::`, and when no function or several functions fit.
    /// The message lists the ids that can be used instead.
    pub fn locate_function(&self, id: &str) -> Result<usize, String> {
        let (name, line) = split_line(id);
        // A name can hold `::` itself, so each `::` can be the one behind the path.
        let splits: Vec<(&str, &str)> = name
            .match_indices("::")
            .map(|(at, _)| (&name[..at], &name[at + 2..]))
            .filter(|(file, function)| !file.is_empty() && !function.is_empty())
            .collect();
        if splits.is_empty() {
            return Err(format!(
                "Invalid function_id format. Expected 'file_path::function_name', got: {id}"
            ));
        }
        let fitting: Vec<usize> = splits
            .iter()
            .flat_map(|(file, function)| self.functions_of(file, function))
            .collect();
        let chosen: Vec<usize> = fitting
            .iter()
            .copied()
            .filter(|&idx| line.is_none_or(|line| self.functions[idx].start_line == line))
            .collect();
        match (chosen.as_slice(), line) {
            ([only], _) | ([only, ..], Some(_)) => Ok(*only),
            ([], _) if fitting.is_empty() => Err(format!("Function not found: {id}")),
            ([], _) => Err(format!(
                "Function not found: {id}. The functions of that name are:\n{}",
                self.list_of_ids(&fitting)
            )),
            (several, None) => Err(format!(
                "{} functions fit '{id}'. Use the function_id of one of them:\n{}",
                several.len(),
                self.list_of_ids(several)
            )),
        }
    }

    fn list_of_ids(&self, positions: &[usize]) -> String {
        let line = |f: &FunctionEntry| {
            let id = self.function_id(&f.file_path, &f.function_name, f.start_line);
            let signature = f.signature.split_whitespace().collect::<Vec<_>>().join(" ");
            format!("  {id}  {signature}")
        };
        positions
            .iter()
            .map(|&idx| line(&self.functions[idx]))
            .collect::<Vec<_>>()
            .join("\n")
    }
}
