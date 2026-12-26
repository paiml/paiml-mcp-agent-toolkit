# Java, Kotlin and Scala

What pmat measures in these languages. "No" means that the command says so; it does not report an
empty result as a clean one.

| Command | Java | Kotlin | Scala |
|---|---|---|---|
| `pmat analyze complexity` | yes | yes | no |
| `pmat analyze big-o` | yes | no | no |
| `pmat analyze satd` | yes | yes | yes |
| `pmat analyze churn` | yes | yes | yes |
| `pmat tdg` | yes | yes | yes |
| `pmat analyze dead-code` | no | no | no |
| `pmat context`, `pmat query` | no | no | no |

`pmat analyze complexity` lists each method with its lines:

```text
Functions in File
  1. largest (line 11-19) - Cyclomatic: 3, Cognitive: 5
  2. add (line 6-9) - Cyclomatic: 1, Cognitive: 0
```

`pmat tdg` reads the text of a file, not its syntax tree. It prints how sure it is about the
language, for example `Language: Java (confidence: 18%)`.
