## Summary

### List methods, and name the lines that cannot be read (#2739)
`extract --list` showed a Python, TypeScript or JavaScript class as one item. Its methods and inner classes are in `children` now, like the items of a module.

A part of a file with a syntax error was missing from the list, and nothing said so. `unreadable_lines` and a line on stderr name it. JSX was such a part, because it was read as TypeScript without JSX.

Abstract classes and generator functions are found, and the items of a module inside of a module belong to the inner one.

### Find the methods of Python, TypeScript, JavaScript and C++ classes (#2754)
The index had only functions outside of a class. A class was one item that the index skips, and the name of a C++ method was not recognised. Methods are in the index now as `Class::method`, for `query` and for `embed sync`.

A call names only the last part of such a name, so the index knows a function by this part as well. Before, a C++ function in a namespace never had a caller.

The marker in the index changes, so that an existing index is rebuilt once. Its unchanged files would never get their methods otherwise.

Refs #2754
Refs #2739

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
