//! What the checks read in a YAML file without a parser.

/// The lines that are neither blank nor a comment.
pub(super) fn code(yaml: &str) -> Vec<&str> {
    let is_code = |line: &&str| !line.trim().is_empty() && !line.trim().starts_with('#');
    yaml.lines().filter(is_code).collect()
}

/// The lines below `key`, which stands `indent` spaces from the margin.
pub(super) fn block<'a, 'l>(
    lines: &'a [&'l str],
    indent: usize,
    key: &str,
) -> Option<&'a [&'l str]> {
    let indent_of = |line: &str| line.len() - line.trim_start_matches(' ').len();
    let is_key = |line: &str| {
        indent_of(line) == indent && !line.trim().starts_with('-') && line.contains(':')
    };
    let at = lines.iter().position(|line| {
        is_key(line) && line.split_once(':').is_some_and(|(k, _)| k.trim() == key)
    })?;
    let below = &lines[at + 1..];
    let end = below
        .iter()
        .position(|line| is_key(line) || indent_of(line) < indent);
    Some(&below[..end.unwrap_or(below.len())])
}

/// A value without its quotes, unless nothing is left.
pub(super) fn unquoted(value: &str) -> Option<String> {
    let value = value.trim().trim_matches('"').trim_matches('\'').trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// One item of a list: a plain value, or fields.
#[derive(Default)]
pub(super) struct Item<'a> {
    plain: Option<&'a str>,
    fields: Vec<(&'a str, &'a str)>,
}

impl<'a> Item<'a> {
    fn add(&mut self, line: &'a str) {
        match line.split_once(':') {
            Some((key, value)) => self.fields.push((key.trim(), value)),
            None if self.fields.is_empty() => self.plain = Some(line),
            None => {}
        }
    }

    /// What stands behind `key:`, as written.
    pub(super) fn raw(&self, key: &str) -> Option<&'a str> {
        let mut fields = self.fields.iter();
        fields.find(|(name, _)| *name == key).map(|(_, v)| *v)
    }

    /// The value of `key`, without quotes.
    pub(super) fn text(&self, key: &str) -> Option<String> {
        self.raw(key).and_then(unquoted)
    }
}

/// The items of the list under a top-level key. Nothing if the key is missing or
/// its list is `[]`.
pub(super) fn list_items<'a>(yaml: &'a str, key: &str) -> Option<Vec<Item<'a>>> {
    let lines = code(yaml);
    let is_top_level = |line: &str| !line.starts_with([' ', '\t', '-']);
    let at = lines.iter().position(|line| {
        is_top_level(line) && line.split_once(':').is_some_and(|(k, _)| k.trim() == key)
    })?;
    let (_, value) = lines[at].split_once(':')?;
    let value = value.trim();
    if !value.is_empty() && !value.starts_with('#') {
        return flow_list(value);
    }

    let mut items: Vec<Item> = Vec::new();
    for line in lines[at + 1..]
        .iter()
        .take_while(|line| !is_top_level(line))
    {
        let line = line.trim();
        let after_dash = line.strip_prefix('-').map(str::trim);
        if after_dash.is_some() || items.is_empty() {
            items.push(Item::default());
        }
        let text = after_dash.unwrap_or(line);
        if let (Some(item), false) = (items.last_mut(), text.is_empty()) {
            item.add(text);
        }
    }
    Some(items)
}

/// The items of `[a, "b"]`.
fn flow_list(value: &str) -> Option<Vec<Item<'_>>> {
    let inner = value.strip_prefix('[')?.strip_suffix(']')?;
    let plain = |text| Item {
        plain: Some(text),
        fields: Vec::new(),
    };
    (!inner.trim().is_empty()).then(|| inner.split(',').map(plain).collect())
}

/// The names under `kani_harnesses:`, written `- name` or `- name: name`.
pub(super) fn kani_harness_names(yaml: &str) -> Option<Vec<String>> {
    let harnesses = list_items(yaml, "kani_harnesses")?;
    let names = harnesses.iter().filter_map(|harness| {
        let plain = harness.plain.and_then(unquoted);
        plain.or_else(|| harness.text("name"))
    });
    Some(names.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn harnesses(yaml: &str) -> Option<Vec<String>> {
        kani_harness_names(yaml)
    }

    #[test]
    fn a_list_is_read_in_each_way_to_write_it() {
        for yaml in [
            "kani_harnesses:\n- a\n- b\n",
            "kani_harnesses:\n  - \"a\"\n  - 'b'\n",
            "kani_harnesses:\n  - name: a\n    sha: 1\n  - sha: 2\n    name: b\n",
            "kani_harnesses: [a, \"b\"]\n",
            "x:\n  - c\nkani_harnesses:\n# note\n\n- a\n- b\ny:\n  - d\n",
        ] {
            assert_eq!(harnesses(yaml).expect(yaml), ["a", "b"], "{yaml}");
        }
        for yaml in ["", "kani_harnesses: []\n", "other:\n  - a\n"] {
            assert!(harnesses(yaml).is_none(), "{yaml}");
        }
        assert!(harnesses("kani_harnesses:\n").expect("a key").is_empty());
    }

    #[test]
    fn a_block_ends_at_the_next_key_of_its_level() {
        let yaml = "a:\n  b:\n    c: 1\n    # note\n    - d\n  e:\n    f: 2\ng: 3\n";
        let lines = code(yaml);
        let a = block(&lines, 0, "a").expect("a");
        assert_eq!(a.len(), 5);
        assert_eq!(block(a, 2, "b").expect("b"), ["    c: 1", "    - d"]);
        assert!(block(a, 2, "g").is_none());
    }
}
