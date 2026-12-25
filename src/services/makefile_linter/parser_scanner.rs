// SWAR-optimized scanning and line-type detection
// Included by parser.rs - shares parent module scope (no `use` imports here)

impl<'src> MakefileParser<'src> {
    // SWAR-optimized character search
    


    fn find_assignment_or_colon(&self) -> Option<LineType> {
        let bytes = self.input.as_bytes();
        let mut pos = self.cursor;

        while pos < bytes.len() && bytes[pos] != b'\n' {
            if let Some(line_type) = self.check_char_at_position(bytes, pos) {
                return Some(line_type);
            }
            pos += 1;
        }

        None
    }

    fn check_char_at_position(&self, bytes: &[u8], pos: usize) -> Option<LineType> {
        match bytes[pos] {
            b':' => self.check_colon_operator(bytes, pos),
            b'=' => Some(LineType::Assignment(pos, AssignmentOp::Deferred)),
            b'?' => self.check_two_char_operator(bytes, pos, b'=', AssignmentOp::Conditional),
            b'+' => self.check_two_char_operator(bytes, pos, b'=', AssignmentOp::Append),
            b'!' => self.check_two_char_operator(bytes, pos, b'=', AssignmentOp::Shell),
            _ => None,
        }
    }

    fn check_colon_operator(&self, bytes: &[u8], pos: usize) -> Option<LineType> {
        // A run of colons terminated by '=' is an assignment, not a rule.
        // POSIX 2012 added `::=` and GNU Make 4.4 added `:::=`; both used to
        // match the bare `b':'` arm and be reported as a double-colon rule, so
        // `X ::= hello` yielded a target named `X` and a bogus "should probably
        // be declared .PHONY" violation for a variable definition.
        let mut colons = 0;
        while pos + colons < bytes.len() && bytes[pos + colons] == b':' {
            colons += 1;
        }
        if bytes.get(pos + colons) == Some(&b'=') {
            return Some(LineType::Assignment(pos, AssignmentOp::Immediate));
        }
        Some(LineType::Rule(pos, colons >= 2))
    }

    fn check_two_char_operator(
        &self,
        bytes: &[u8],
        pos: usize,
        second_char: u8,
        op: AssignmentOp,
    ) -> Option<LineType> {
        if pos + 1 < bytes.len() && bytes[pos + 1] == second_char {
            Some(LineType::Assignment(pos, op))
        } else {
            None
        }
    }
}
