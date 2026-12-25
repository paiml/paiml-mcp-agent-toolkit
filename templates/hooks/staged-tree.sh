# The checks read the files here.
PMAT_TREE="."

# A commit takes the staged version of a file and nothing that is not staged. So when the working
# tree has anything else, the checks read a copy of what is staged.
_pmat_read_staged_files() {
    if [ -z "$(git --no-optional-locks status --porcelain 2> /dev/null | grep '^.[^ ]')" ]; then
        return 0
    fi
    PMAT_TREE=$(mktemp -d)
    trap 'rm -rf "$PMAT_TREE"' EXIT
    if ! git checkout-index --all --prefix="$PMAT_TREE/"; then
        echo "❌ The staged files could not be copied to $PMAT_TREE, so nothing was checked"
        exit 1
    fi
}

