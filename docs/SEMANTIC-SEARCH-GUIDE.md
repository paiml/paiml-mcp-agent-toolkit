# Semantic Search

Find functions by what they do instead of by their name. pmat calculates the vectors itself, from the words in your code. It needs no API key and sends nothing anywhere.

For most questions, `pmat query "error handling"` is the better start: it needs no separate index and ranks by quality too. Use the commands on this page to compare code by its words.

## Index the project

```bash
pmat embed sync                      # the project in the current folder
pmat embed sync --path ../other      # another project
pmat embed sync --language rust      # only one language
pmat embed status                    # how many functions are in the index
pmat embed clear --confirm           # delete the index
```

The index is the file `.pmat/embeddings.db` in the project. Run `pmat embed sync` again after you have changed code.

## Search

```bash
pmat semantic search "read a number and report an error"
pmat semantic search "discount" --search-mode keyword
pmat semantic search "price" --search-mode vector --language rust --limit 5
pmat semantic search "price" --format json
```

| `--search-mode` | Finds |
|---|---|
| `hybrid` (default) | both of the following in one list |
| `keyword` | lines that contain the words |
| `vector` | functions whose words are similar |

The words count, not their meaning: "sign in" does not find a function that only says `login`.

## Similar code

```bash
pmat semantic similar src/cart.rs --limit 5
```

This lists functions that resemble the ones in the file. The file must be in the index.

## Groups and topics

These two commands read the source files themselves and need no index:

```bash
pmat analyze cluster --method kmeans --k 5
pmat analyze cluster --method dbscan
pmat analyze topics --num-topics 5 --language rust
```

`cluster` groups files with similar words. `topics` lists the words that appear together most often. `--method hierarchical` is the third way to group.

## When something does not work

| What you see | What helps |
|---|---|
| `File not indexed` | `pmat embed sync`, then the path as the search results print it |
| No results | `pmat embed status`; if it says 0, run `pmat embed sync` |
| Results from an old state | `pmat embed sync` |
