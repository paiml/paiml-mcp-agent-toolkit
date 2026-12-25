# Clippy automation

pmat does not fix clippy warnings. `pmat analyze clippy` lists them and changes no file. The
[clippy guide](clippy-automatic-fixes-guide.md) describes it. To apply fixes, use
`cargo clippy --fix`.

An earlier version of this page described a command that applies the fixes, with speeds and success
rates. The command never existed, and nothing backs up the numbers.
