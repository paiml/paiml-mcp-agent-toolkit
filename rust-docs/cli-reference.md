# CLI Reference

## Formal Grammar

```ebnf
command     ::= binary-name [global-opts] subcommand [subcommand-opts]
binary-name ::= "pmat"
global-opts ::= "--mode" mode-value
mode-value  ::= "cli" | "mcp"
subcommand  ::= "generate" | "scaffold" | "list" | "search" | "validate" | "context" | "analyze"
analyze     ::= "analyze" ("churn" | "complexity" | "dag" | "dead-code" | "deep-context" | 
                           "big-o" | "makefile-lint" | "proof-annotations" | "graph-metrics" |
                           "name-similarity" | "defect-prediction" | "incremental-coverage" |
                           "symbol-table" | "satd" | "tdg" | "assemblyscript" | "webassembly")
```

## Memory Model

The CLI employs a **zero-copy architecture** for template rendering:

```rust
// Templates stored as Arc<str> for shared immutable access
static TEMPLATE_STORE: Lazy<HashMap<&'static str, Arc<str>>> = Lazy::new(|| {
    let mut map = HashMap::with_capacity(9); // Known template count
    map.insert("makefile/rust/cli", Arc::from(include_str!("../templates/makefile/rust/cli.hbs")));
    map
});
```

## Global Options

### `--mode`
Force specific execution mode. Auto-detected by default based on environment.

- **Values**: `cli`, `mcp`
- **Default**: Auto-detect (MCP when STDIO is redirected)
- **Example**: `pmat --mode mcp`

## Commands

### `demo`

**NEW**: Demonstrate the toolkit's capabilities with protocol-agnostic architecture supporting multiple interfaces.

#### Arguments

- **-p, --path**: Path to analyze (default: current directory)
- **-u, --url**: GitHub URL to analyze (alternative to path)
- **--format**: Output format (`table`, `json`, `yaml`)
- **--web**: Launch web-based demo interface
- **--no-browser**: Don't open browser automatically (for web mode)
- **--port**: Port for web server (default: 3030)
- **--cli**: Force CLI-only mode
- **--protocol**: Protocol to use for demo (`cli`, `http`, `mcp`, `all`)
- **--show-api**: Show API introspection information
- **--export**: Export format (`markdown`, `json`, `sarif`) - save analysis results
- **--target-nodes**: Target number of nodes for graph reduction (default: 50)
- **--max-edges**: Maximum edges before triggering PageRank pruning (default: 400)
- **--pagerank-iterations**: Number of PageRank iterations for importance scoring (default: 10)

#### Protocol Modes

The demo command supports multiple protocol interfaces:

1. **CLI Protocol** (`--protocol cli`): Direct command-line execution with formatted output
2. **HTTP Protocol** (`--protocol http`): REST API demonstration (placeholder)
3. **MCP Protocol** (`--protocol mcp`): JSON-RPC 2.0 Model Context Protocol interface
4. **All Protocols** (`--protocol all`): Compare behavior across all protocols

#### API Introspection

When using `--show-api`, the demo displays detailed information about how the tool translates high-level requests into internal commands:

- **CLI Mode**: Shows exact command-line invocation
- **MCP Mode**: Displays JSON-RPC request/response format
- **HTTP Mode**: Shows REST API endpoints and parameters

#### Configuration

The demo system supports configuration through `.paiml-display.yaml` file with hot-reload capabilities:

```yaml
version: "1.0"
panels:
  dependency:
    max_nodes: 20        # Maximum nodes in dependency graph
    max_edges: 60        # Maximum edges before reduction
    grouping: module     # Grouping strategy: module, directory, none
  complexity:
    threshold: 15        # Complexity threshold for highlighting
    max_items: 50        # Maximum items to display
  churn:
    days: 30            # Analysis period in days
    max_items: 20       # Maximum churn items to show
  context:
    include_ast: true   # Include AST analysis
    include_metrics: true # Include quality metrics
    max_file_size: 500000 # Maximum file size to analyze
export:
  formats: ["markdown", "json", "sarif"] # Available export formats
  include_metadata: true  # Include analysis metadata
  include_raw_data: false # Include raw analysis data
performance:
  cache_enabled: true   # Enable analysis caching
  cache_ttl: 3600      # Cache time-to-live in seconds
  parallel_workers: 4   # Number of parallel workers
```

#### Export Formats

The demo supports multiple export formats for analysis results:

1. **Markdown** (`--export markdown`): Human-readable report with Mermaid diagrams
2. **JSON** (`--export json`): Structured data for programmatic consumption
3. **SARIF** (`--export sarif`): Static Analysis Results Interchange Format for CI/CD

#### Examples

```bash
# Basic demo with table output
pmat demo

# Demo with specific protocol and API introspection
pmat demo --protocol cli --show-api

# Analyze GitHub repository with MCP protocol
pmat demo --url https://github.com/user/repo --protocol mcp


# Compare all protocols
pmat demo --protocol all --format json

```

### `generate` (aliases: `gen`, `g`)

Generate a single template file with zero-copy rendering.

#### Performance Characteristics

| Phase | Latency (p99) | Memory | Allocations |
|-------|---------------|--------|-------------|
| Parse | 0.1ms | 4KB | 12 |
| Validate | 0.2ms | 2KB | 8 |
| Render | 2.5ms | 64KB | 127 |
| **Total** | **2.8ms** | **70KB** | **147** |

#### Arguments

- **category** (required): Template category (e.g., `makefile`, `readme`, `gitignore`)
- **template** (required): Template path within category (e.g., `rust/cli`)
- **-p, --param** (repeated): Parameters as key=value pairs
- **-o, --output**: Output file path (defaults to stdout)
- **--create-dirs**: Create parent directories if they don't exist

#### Type System Integration

Parameter parsing leverages Rust's type system for zero-cost abstractions:

```rust
#[derive(Debug, Clone)]
pub enum TypedValue {
    Bool(bool),
    Integer(i64),
    String(SmartString), // Small string optimization
}

impl FromStr for TypedValue {
    type Err = Infallible;
    
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "true" => TypedValue::Bool(true),
            "false" => TypedValue::Bool(false),
            s if let Ok(n) = s.parse::<i64>() => TypedValue::Integer(n),
            s => TypedValue::String(SmartString::from(s)),
        })
    }
}
```

#### Examples

```bash
# Generate Makefile for Rust CLI project
pmat generate makefile rust/cli \
  -p project_name=my-project \
  -p has_tests=true \
  -p has_benchmarks=false \
  -o Makefile

# Generate .gitignore to stdout
pmat generate gitignore rust/cli
```

### `scaffold`

Scaffold complete project structure with parallel template generation.

#### Concurrency Model

Template generation is **embarrassingly parallel** for batch operations:

```rust
pub fn scaffold_parallel(templates: Vec<TemplateRequest>) -> Result<Vec<GeneratedFile>> {
    templates
        .into_par_iter()
        .map(|req| generate_single(req))
        .collect::<Result<Vec<_>, _>>()
}
```

#### Arguments

- **toolchain** (required): Target toolchain (`rust`, `deno`, `python-uv`)
- **-t, --templates** (required): Comma-separated list of templates to generate
- **-p, --param** (repeated): Parameters as key=value pairs
- **--parallel**: Parallelism level (default: CPU count)

#### Examples

```bash
```

### `list`

List available templates with filtering options.

#### Arguments

- **--toolchain**: Filter by specific toolchain
- **--category**: Filter by template category
- **--format**: Output format (`table`, `json`, `yaml`)

#### Examples

```bash
# List all templates in table format
pmat list

# List Rust templates as JSON
pmat list --toolchain rust --format json
```

### `search`

Search templates using fuzzy matching with relevance scoring.

#### Arguments

- **query** (required): Search query string
- **--toolchain**: Filter by specific toolchain
- **--limit**: Maximum results to display (default: 20)

#### Examples

```bash
# Search for makefile templates
pmat search makefile

# Search Rust-specific templates
pmat search cli --toolchain rust --limit 10
```

### `validate`

Validate template parameters before generation.

#### Arguments

- **uri** (required): Template URI to validate
- **-p, --param** (repeated): Parameters to validate

#### Examples

```bash
# Validate makefile parameters
pmat validate template://makefile/rust/cli \
  -p project_name=my-project \
  -p has_tests=true
```

### `context`

Generate project context through AST analysis with persistent caching.

#### Cache Architecture

```rust
pub struct CacheHierarchy {
    l1: Arc<DashMap<CacheKey, CacheEntry>>,      // Thread-local, 100 entries
    l2: Arc<RwLock<LruCache<CacheKey, Arc<[u8]>>>>, // Shared, 1000 entries  
    l3: MmapCache,                                // Memory-mapped, unbounded
}
```

#### Arguments

- **toolchain** (required): Target toolchain for analysis
- **-p, --project-path**: Project path to analyze (default: current directory)
- **-o, --output**: Output file path
- **--format**: Output format (`markdown`, `json`)

#### Examples

```bash

```

### `analyze`

Analyze code metrics and patterns with subcommands.

#### Subcommands

##### `analyze churn`

Analyze code change frequency using git history.

**Arguments:**
- **-p, --project-path**: Project path (default: current directory)
- **-d, --days**: Number of days to analyze (default: 30)
- **--format**: Output format (`summary`, `json`, `markdown`, `csv`)
- **-o, --output**: Output file path

**Examples:**
```bash
# Analyze last 30 days of code churn
pmat analyze churn

# Generate markdown report for last week
pmat analyze churn \
  -d 7 \
  --format markdown \
  -o HOTSPOTS.md
```

##### `analyze complexity`

Analyze code complexity metrics with configurable thresholds and file ranking.

**Arguments:**
- **-p, --project-path**: Project path (default: current directory)
- **--toolchain**: Override detected toolchain
- **--format**: Output format (`summary`, `full`, `json`, `sarif`)
- **-o, --output**: Output file path
- **--max-cyclomatic**: Custom cyclomatic complexity threshold
- **--max-cognitive**: Custom cognitive complexity threshold
- **--include**: Include file patterns (e.g., `**/*.rs`)
- **--watch**: Watch mode for continuous analysis (not yet implemented)
- **--top-files**: Number of top complex files to show (0 = show all violations)

**File Ranking System:**

The `--top-files` flag enables a sophisticated ranking system that identifies the most complex files using a composite scoring algorithm:

- **Cyclomatic Complexity** (40% weight): Number of linearly independent paths
- **Cognitive Complexity** (40% weight): How difficult code is to understand  
- **Function Count** (20% weight): Number of functions/methods in the file

The ranking table includes:
- Function count per file
- Maximum cyclomatic complexity
- Average cognitive complexity
- Halstead effort estimate
- Total composite score (0-100 scale)

**Examples:**
```bash
# Analyze with default thresholds
pmat analyze complexity

# Show top 5 most complex files
pmat analyze complexity --top-files 5

# Generate SARIF report for IDE integration
pmat analyze complexity \
  --format sarif \
  --max-cyclomatic 15 \
  --max-cognitive 20 \
  -o complexity.sarif

# Analyze specific files with top 3 ranking
pmat analyze complexity \
  --include "src/**/*.rs" \
  --include "tests/**/*.rs" \
  --top-files 3

# JSON output with ranking data
pmat analyze complexity \
  --top-files 10 \
  --format json \
  -o complexity-report.json
```

##### `analyze dag`

Generate dependency graphs using Mermaid syntax.

**Arguments:**
- **--dag-type**: Type of graph (`call-graph`, `import-graph`, `inheritance`, `full-dependency`)
- **-p, --project-path**: Project path (default: current directory)
- **-o, --output**: Output file path
- **--max-depth**: Maximum graph traversal depth
- **--filter-external**: Filter out external dependencies
- **--show-complexity**: Include complexity metrics in graph

**Examples:**
```bash
# Generate call graph
pmat analyze dag \
  --dag-type call-graph \
  -o call-graph.mmd

# Generate import graph with complexity
pmat analyze dag \
  --dag-type import-graph \
  --show-complexity \
  --max-depth 3 \
  --filter-external
```

##### `analyze deep-context`

**NEW**: Generate comprehensive deep context analysis combining multiple analysis types into unified quality assessment.

**Arguments:**
- **-p, --project-path**: Project path to analyze (default: current directory)
- **--format**: Output format (`markdown`, `json`, `sarif`)
- **-o, --output**: Output file path
- **--period-days**: Period for churn analysis (default: 30 days)
- **--dag-type**: DAG type for dependency analysis (`call-graph`, `import-graph`, `inheritance`, `full-dependency`)
- **--include-pattern**: Include file patterns (can be specified multiple times)
- **--exclude-pattern**: Exclude file patterns (can be specified multiple times)
- **--cache-strategy**: Cache usage strategy (`normal`, `force-refresh`, `offline`)
- **--top-files**: Number of top files to show (0 = all, default: 10)

**Rejected flags**: `--full`, `--include`, `--exclude`, `--max-depth` and `--parallel` are accepted by the parser but not implemented, and since #915 the command exits 1 rather than ignoring them. Use `--include-pattern` / `--exclude-pattern` to select files and `--top-files` to size the report.

**Multi-Analysis Pipeline:**

Deep context analysis combines multiple analysis types:

1. **AST Analysis**: Abstract syntax tree parsing and symbol extraction
2. **Complexity Analysis**: McCabe Cyclomatic and Cognitive complexity metrics
3. **Churn Analysis**: Git history and change frequency tracking
4. **DAG Analysis**: Dependency graph generation and visualization
5. **Dead Code Analysis**: Unused code detection with confidence scoring
6. **SATD Analysis**: Self-Admitted Technical Debt detection from comments
7. **Defect Probability**: ML-based defect prediction and hotspot identification

**Quality Scorecard Features:**

- **Overall Health Score** (0-100): Composite quality assessment
- **Maintainability Index**: Code maintainability metrics
- **Technical Debt Hours**: Estimated effort to address debt
- **Defect Correlation**: Cross-analysis insights and risk prediction
- **Prioritized Recommendations**: AI-generated actionable improvement suggestions

**Performance Characteristics:**

- **Parallel Execution**: Tokio-based concurrent analysis using JoinSet
- **Cache Integration**: Smart caching strategies for incremental analysis
- **Memory Efficiency**: Optimized data structures with streaming output
- **Analysis Time**: ~2.5ms for focused analysis, ~8 seconds for full project

**Examples:**
```bash
# Basic deep context analysis with markdown output
pmat analyze deep-context

# Targeted analysis with specific components
pmat analyze deep-context \
  --include "complexity,churn,satd" \
  --format json \
  -o deep-context.json

# Full analysis with all components and SARIF output
pmat analyze deep-context \
  --include "ast,complexity,churn,dag,dead-code,satd,defect-probability" \
  --format sarif \
  --period-days 90 \
  --cache-strategy force-refresh \
  -o analysis.sarif

# Comprehensive analysis with custom patterns
pmat analyze deep-context \
  --include "complexity,dead-code,satd" \
  --include-pattern "src/**/*.rs" \
  --include-pattern "tests/**/*.rs" \
  --exclude-pattern "**/target/**" \
  --parallel 8 \
  --full \
  --format markdown \
  -o DEEP_CONTEXT.md

# Performance-optimized analysis with offline cache
pmat analyze deep-context \
  --include "complexity,churn" \
  --cache-strategy offline \
  --max-depth 5 \
  --format json
```

##### `analyze dead-code`

Analyze unused code detection with confidence scoring.

**Arguments:**
- **-p, --project-path**: Project path to analyze (default: current directory)
- **--format**: Output format (`summary`, `detailed`, `json`, `sarif`)
- **-o, --output**: Output file path
- **--confidence-threshold**: Minimum confidence for dead code detection (0.0-1.0, default: 0.7)
- **--include-patterns**: File patterns to include in analysis
- **--exclude-patterns**: File patterns to exclude from analysis
- **--entry-points**: Specify entry points for analysis (e.g., `main.rs`, `lib.rs`)
- **--cross-reference**: Enable cross-language reference analysis

**Examples:**
```bash
# Basic dead code analysis
pmat analyze dead-code

# High-confidence detection only
pmat analyze dead-code \
  --confidence-threshold 0.9 \
  --format sarif \
  -o dead-code.sarif
```

##### `analyze duplicates`

**NEW**: Detect code duplicates using SIMD-accelerated MinHash algorithms.

**Arguments:**
- **--detection-type**: Type of detection (`exact`, `renamed`, `gapped`, `semantic`, `all`)
- **--threshold**: Similarity threshold for semantic clones (0.0-1.0, default: 0.85)
- **--gpu**: Use GPU acceleration if available
- **--perf**: Output performance metrics
- **--format**: Output format (`summary`, `detailed`, `json`, `sarif`)
- **-o, --output**: Output file path
- **--min-lines**: Minimum lines of code for duplicate detection (default: 5)

**Examples:**
```bash
# Fast structural duplicate detection
pmat analyze duplicates --detection-type exact

# Comprehensive semantic duplicate detection
pmat analyze duplicates --detection-type all --threshold 0.8

```

##### `analyze defect-prediction`

**NEW**: ML-based defect prediction using feature vectors and confidence scoring.

**Arguments:**
- **--min-confidence**: Minimum confidence threshold (0.0-1.0, default: 0.7)
- **--explain**: Include feature importance breakdown
- **--sarif**: Output SARIF format for IDE integration
- **--format**: Output format (`summary`, `detailed`, `json`, `sarif`)
- **-o, --output**: Output file path

**Examples:**
```bash


```

##### `analyze comprehensive`

**NEW**: Multi-dimensional analysis combining all analysis types with parallel execution.

**Arguments:**
- **--format**: Output format (`summary`, `detailed`, `json`, `markdown`, `sarif`)
- **--include-duplicates**: Enable duplicate detection analysis
- **--include-dead-code**: Enable dead code analysis
- **--include-defects**: Enable defect prediction analysis
- **--include-complexity**: Enable complexity analysis
- **--include-tdg**: Enable TDG (Technical Debt Gradient) analysis
- **--confidence-threshold**: Minimum confidence threshold for predictions (default: 0.5)
- **--min-lines**: Minimum lines of code for analysis (default: 10)
- **--include**: Include file patterns (e.g., `**/*.rs`)
- **--exclude**: Exclude file patterns (e.g., `**/target/**`)
- **-o, --output**: Output file path
- **--perf**: Show performance metrics for each analysis component
- **--executive-summary**: Generate executive summary only (faster analysis)

**Performance Characteristics:**
- **Duplicate detection**: ~84ms for 200-file codebase
- **Dead code analysis**: ~7ms analysis time
- **Defect prediction**: ~45ms ML inference
- **Complexity analysis**: ~36ms processing
- **Total comprehensive**: ~143ms for full analysis

**Examples:**
```bash
# Basic comprehensive analysis
pmat analyze comprehensive

# Full analysis with all components and performance metrics
pmat analyze comprehensive \
  --include-duplicates \
  --include-dead-code \
  --include-defects \
  --include-complexity \
  --include-tdg \
  --perf \
  --format detailed

# Executive summary for quick assessment
pmat analyze comprehensive --executive-summary --format markdown
```

##### `analyze graph-metrics`

**NEW**: Vectorized graph analytics with PageRank and centrality computation.

**Arguments:**
- **--metrics**: Metrics to compute (`centrality`, `pagerank`, `clustering`, `components`, `all`)
- **--pagerank-seeds**: Personalized PageRank seed nodes
- **--graphml**: Export as GraphML format
- **--format**: Output format (`summary`, `detailed`, `json`)
- **-o, --output**: Output file path

**Examples:**
```bash
# Compute all graph metrics
pmat analyze graph-metrics --metrics all

# Personalized PageRank analysis
pmat analyze graph-metrics \
  --metrics pagerank \
  --pagerank-seeds main.rs,lib.rs \
  --format json
```

##### `analyze name-similarity`

**NEW**: Semantic name similarity using embeddings and phonetic matching.

**Arguments:**
- **query**: Name to search for
- **--top-k**: Number of results (default: 10)
- **--phonetic**: Include phonetic matches
- **--scope**: Search scope (`functions`, `types`, `variables`, `all`)
- **--format**: Output format (`summary`, `detailed`, `json`)

**Examples:**
```bash
# Find similar function names
pmat analyze name-similarity "calculateTotal" --scope functions

# Phonetic similarity search
pmat analyze name-similarity "proces" --phonetic --top-k 5
```

##### `analyze big-o`

**NEW**: Detect algorithmic complexity with confidence scores.

**Arguments:**
- **-p, --project-path**: Project path (default: current directory)
- **--min-complexity**: Minimum complexity to report (e.g., "O(n^2)")
- **--min-confidence**: Minimum confidence threshold (0.0-1.0)
- **--include-evidence**: Show detailed evidence
- **--format**: Output format (`summary`, `detailed`, `json`)
- **--top-k**: Limit results to top K functions

**Examples:**
```bash
# Basic Big-O analysis
pmat analyze big-o

```

##### `analyze makefile`

**NEW**: Lint Makefiles with 50+ quality rules.

**Arguments:**
- **--makefile**: Path to Makefile (default: ./Makefile)
- **--min-severity**: Minimum severity level (`info`, `warning`, `error`)
- **--format**: Output format (`human`, `json`, `sarif`, `checkmake`)
- **--pedantic**: Enable all rules including pedantic
- **--fix**: Apply auto-fixes
- **--config**: Configuration file path

**Examples:**
```bash
# Basic linting
pmat analyze makefile

# Fix issues automatically
pmat analyze makefile --fix

```

##### `analyze proof-annotations`

**NEW**: Lightweight formal verification for code properties.

**Arguments:**
- **-p, --project-path**: Project path (default: current directory)
- **--property-type**: Filter by property type (`nullability`, `bounds`, `aliasing`)
- **--high-confidence-only**: Only show high confidence properties
- **--include-evidence**: Include detailed evidence
- **--format**: Output format (`summary`, `detailed`, `json`)

**Examples:**
```bash
# Basic provability analysis
pmat analyze proof-annotations

# Focus on null safety
pmat analyze proof-annotations --property-type nullability --high-confidence-only
```

##### `analyze incremental-coverage`

**NEW**: Analyze coverage changes since base branch.

**Arguments:**
- **-p, --project-path**: Project path (default: current directory)
- **-b, --base-branch**: Base branch for comparison (default: main)
- **--coverage-format**: Input format (`lcov`, `cobertura`, `jacoco`)
- **--min-coverage**: Minimum coverage for new code
- **--format**: Output format (`summary`, `detailed`, `json`)

**Examples:**
```bash
# Check coverage for PR
pmat analyze incremental-coverage --base-branch main

```

##### `analyze symbol-table`

**NEW**: Generate comprehensive symbol tables.

**Arguments:**
- **-p, --project-path**: Project path (default: current directory)
- **--include-private**: Include private symbols
- **--cross-reference**: Generate cross-references
- **--format**: Output format (`summary`, `json`, `ctags`)
- **-o, --output**: Output file path

**Examples:**
```bash
# Generate symbol table
pmat analyze symbol-table --format json -o symbols.json

```

### `refactor`

**NEW**: Automated refactoring engine with interactive and batch modes.

#### Subcommands

##### `refactor auto`

**AI-powered automated refactoring** that enforces extreme quality standards.

**Arguments:**
- **-p, --project-path**: Project path to refactor (default: current directory)
- **--max-iterations**: Maximum iterations to run (default: 10)
- **--quality-profile**: Quality profile (`standard`, `strict`, `extreme`) (default: extreme)
- **--format**: Output format (`summary`, `detailed`, `json`) (default: detailed)
- **--dry-run**: Show what would be done without making changes
- **--skip-compilation**: Skip compilation checks (faster but less safe)
- **--skip-tests**: Skip test execution (not recommended)
- **--checkpoint**: Checkpoint file for resumable refactoring
- **-v, --verbose**: Enable verbose output

**Quality Standards (Extreme Profile):**
- Test coverage ≥ 80% per file
- Cyclomatic complexity ≤ 10 (target: 5)
- Zero SATD (no TODO, FIXME, HACK)
- Zero lint violations (pedantic + nursery)

**Prioritization:**
1. Compilation errors (highest priority)
2. Lint violations (sorted by count)
3. High complexity functions (>10)
4. SATD items
5. Coverage gaps (<80%)

**Examples:**
```bash
# Run automated refactoring
pmat refactor auto

# Dry run with JSON output
pmat refactor auto --dry-run --format json

# Resume from checkpoint
pmat refactor auto --checkpoint refactor-state.json

# Limited iterations
pmat refactor auto --max-iterations 5 --verbose
```

##### `refactor interactive`

Interactive refactoring with step-by-step guidance.

**Arguments:**
- **-p, --project-path**: Project path (default: current directory)
- **--explain**: Explanation level (`minimal`, `normal`, `detailed`)
- **--checkpoint**: Checkpoint file for state persistence
- **--target-complexity**: Target complexity threshold
- **--steps**: Maximum steps to execute
- **--config**: Configuration file path

**Examples:**
```bash
# Start interactive session
pmat refactor interactive

# Limited steps with target
pmat refactor interactive --steps 5 --target-complexity 15
```

##### `refactor serve`

Batch refactoring server for large-scale operations.

**Arguments:**
- **--refactor-mode**: Mode (`batch`, `interactive`)
- **-c, --config**: JSON configuration file
- **-p, --project**: Project directory
- **--parallel**: Number of parallel workers
- **--memory-limit**: Memory limit in MB
- **--batch-size**: Files per batch
- **--priority**: Priority expression
- **--checkpoint-dir**: Checkpoint directory
- **--resume**: Resume from checkpoint
- **--auto-commit**: Auto-commit template
- **--max-runtime**: Maximum runtime in seconds

**Examples:**
```bash
# Batch refactoring
pmat refactor serve --config refactor.json

```

##### `refactor status`

Show current refactoring status.

**Arguments:**
- **--checkpoint**: Checkpoint file
- **--format**: Output format (`json`, `yaml`, `summary`)

##### `refactor resume`

Resume refactoring from checkpoint.

**Arguments:**
- **--checkpoint**: Checkpoint file
- **--steps**: Maximum steps
- **--explain**: Override explanation level

##### `refactor docs`

**NEW**: AI-assisted documentation cleanup and refactoring that enforces Zero Tolerance Quality Standards.

**Arguments:**
- **-p, --project-path**: Project path to analyze (default: current directory)
- **--dry-run**: Show what would be done without making changes
- **--auto-remove**: Automatically remove files without confirmation
- **--backup**: Create backup before removing files (default: true when auto-removing)
- **--backup-dir**: Directory for backups (default: .pmat-backup)
- **--format**: Output format (`summary`, `detailed`, `json`, `interactive`)
- **--include-docs**: Include docs directory in cleanup (default: true)
- **--include-root**: Include root directory files in cleanup (default: true)
- **--include-scripts**: Include scripts directory in cleanup (default: true)
- **--min-age-days**: Minimum file age in days before considering for removal (default: 0)
- **--temp-patterns**: Additional temporary file patterns to match
- **--status-patterns**: Additional status file patterns to match
- **--artifact-patterns**: Additional artifact patterns to match
- **--preservation-patterns**: Patterns for files to always preserve
- **--show-reasons**: Show detailed reasons for each file classification
- **--verbose**: Enable verbose output

**Pattern Categories:**

1. **Temporary Scripts**: Files matching patterns like `fix-*`, `test-*`, `temp-*`, `tmp-*`, `quick-*`
2. **Status Reports**: Files matching `*_STATUS.md`, `*_PROGRESS.md`, `*_COMPLETE.md`, `*_SUCCESS.md`
3. **Build Artifacts**: Generated files like `*.mmd`, `optimization_state.json`, `complexity_report.json`
4. **Outdated Documentation**: Files with names like `OLD_*`, `DEPRECATED_*`, `OBSOLETE_*`

**Interactive Mode Features:**
- Review each file before removal
- See file content preview
- Choose actions: keep, remove, skip
- Batch operations: keep all, remove all

**Examples:**
```bash
# Dry run to see what would be removed
pmat refactor docs --dry-run

# Interactive review mode
pmat refactor docs --format interactive

# Auto-remove with backup
pmat refactor docs --auto-remove --backup

# Only remove files older than 7 days
pmat refactor docs --min-age-days 7 --auto-remove

# Custom patterns with preservation
pmat refactor docs \
  --temp-patterns "cleanup-*,old-*" \
  --preservation-patterns "*.spec.md,*.design.md" \
  --show-reasons

# Verbose JSON output for automation
pmat refactor docs --format json --verbose --dry-run
```

### `quality-gate`

**NEW**: Comprehensive quality checks with configurable thresholds.

**Arguments:**
- **--complexity-threshold**: Maximum allowed complexity (default: 10)
- **--duplication-threshold**: Maximum duplication percentage (default: 5.0)
- **--coverage-threshold**: Minimum test coverage (default: 80.0)
- **--defect-threshold**: Maximum defect probability (default: 0.3)
- **--format**: Output format (`summary`, `detailed`, `json`, `sarif`, `junit`)
- **-o, --output**: Output file path
- **--fail-on-violation**: Exit with error code on quality gate failures

**Examples:**
```bash
# Basic quality gate with default thresholds
pmat quality-gate

# Strict quality gate for CI/CD
pmat quality-gate \
  --complexity-threshold 8 \
  --duplication-threshold 3.0 \
  --coverage-threshold 90.0 \
  --fail-on-violation \
  --format junit \
  -o quality-results.xml
```

##### `analyze assembly-script`

**NEW in v0.26.2**: Analyze AssemblyScript source code with WebAssembly-specific metrics.

**Arguments:**
- **-p, --project-path**: Project path to analyze (default: current directory)
- **-f, --format**: Output format (`summary`, `full`, `json`, `sarif`)
- **--wasm-complexity**: Include WASM complexity analysis
- **--memory-analysis**: Memory analysis with pool optimization
- **--security**: Security validation checks
- **-o, --output**: Output file path
- **--timeout**: Maximum parsing time in seconds (default: 30)
- **--perf**: Show performance metrics

**Examples:**
```bash
# Basic AssemblyScript analysis
pmat analyze assembly-script

# Full analysis with all features
pmat analyze assembly-script --wasm-complexity --memory-analysis --security

# JSON output for tooling
pmat analyze assembly-script --format json -o analysis.json
```

##### `analyze web-assembly`

**NEW in v0.26.2**: Analyze WebAssembly binary and text formats.

**Arguments:**
- **-p, --project-path**: Project path to analyze (default: current directory)
- **-f, --format**: Output format (`summary`, `full`, `json`, `sarif`)
- **--include-binary**: Include binary WASM (.wasm) files (default: true)
- **--include-text**: Include text WASM (.wat) files (default: true)
- **--memory-analysis**: Memory usage analysis
- **--security**: Security validation
- **--complexity**: Complexity analysis
- **-o, --output**: Output file path
- **--perf**: Show performance metrics

**Examples:**
```bash
# Analyze all WebAssembly files
pmat analyze web-assembly


# Comprehensive analysis
pmat analyze web-assembly --memory-analysis --security --complexity
```

## Environment Variable Expansion

The CLI supports environment variable expansion in default values:

```rust
pub fn expand_env_vars(template: &str) -> String {
    // Simple ${VAR} expansion
    let re = regex::Regex::new(r"\$\{([^}]+)\}").unwrap();
    re.replace_all(template, |caps: &regex::Captures| {
        std::env::var(&caps[1]).unwrap_or_else(|_| caps[0].to_string())
    })
    .to_string()
}
```

## Exit Codes

- **0**: Success
- **1**: General error
- **2**: Invalid arguments
- **3**: Template not found
- **4**: Validation error
- **5**: I/O error

## Performance Considerations

### Zero-Copy Operations

1. **Template Storage**: All templates are compiled into the binary as `&'static str`
2. **Parameter Parsing**: Uses `Cow<str>` to avoid unnecessary allocations
3. **JSON Rendering**: Leverages `simd-json` for SIMD-accelerated parsing

### Memory Efficiency

- **Pre-allocated Buffers**: 64KB read/write buffers
- **Object Pooling**: Reusable buffer pool for concurrent operations
- **Small String Optimization**: Uses `SmartString` for parameter values

### Concurrency

- **Parallel File I/O**: Bounded concurrent file operations
- **Lock-Free Caching**: `DashMap` for thread-safe template access
- **Work Stealing**: Rayon-based parallel iteration

## Commands not yet hand-documented

The sections below are generated from the CLI's own `--help`, one per command that
this reference did not cover. They exist so the drift guard can be a HARD FAILURE
rather than a ratchet: a new command with no entry here now fails
`test_no_undocumented_commands` immediately, instead of being added to a list of
60 exceptions that nobody was going to shrink (#1228).

A generated stub is not a hand-written section and does not pretend to be. It
carries the command's real name and its real summary, which is what the guard
checks; the argument tables, examples and prose are still owed. #1228 step 3 —
generating the WHOLE reference from the command registry and deleting the
markdown-parsing test — is the proper end of this road.

### `agent`

[NOT AVAILABLE in the default build] Claude Code background agent — needs --features agent-daemon

Aliases: `ag`

```bash
pmat agent --help
```

### `agy`

Google Anti-Gravity customizations translator

Aliases: `antigravity`

```bash
pmat agy --help
```

### `brick-score`

ComputeBrick profiling score (0-100 scale) for trueno/realizar ecosystem

Aliases: `brick`, `computebrick`

```bash
pmat brick-score --help
```

### `cache`

Cache strategy management and optimization

```bash
pmat cache --help
```

### `ci-local`

Run local CI simulation (quality gates, clippy, tests, cross-compilation)

Aliases: `ci`, `local-ci`

```bash
pmat ci-local --help
```

### `comply`

PMAT compliance checking and migration system (runs check by default)

Aliases: `compliance`

```bash
pmat comply --help
```

### `config`

Configuration management and settings

```bash
pmat config --help
```

### `cuda-tdg`

CUDA-SIMD Technical Debt Gradient (100-point Popper falsification scoring) Analyzes CUDA PTX, SIMD (AVX2/AVX-512/NEON), and WGPU code for defects Integrates Toyota Production System principles with falsificationist methodology

Aliases: `gpu-tdg`, `simd-tdg`

```bash
pmat cuda-tdg --help
```

### `debug`

Time-travel debugging commands for execution traces

Aliases: `dbg`

```bash
pmat debug --help
```

### `demo-score`

Score demo/book repository quality (0-10 Category G scale)

Aliases: `book-score`, `score-demo`

```bash
pmat demo-score --help
```

### `deps-audit`

Audit dependencies for Sovereign AI stack migration

Aliases: `deps`, `audit-deps`

```bash
pmat deps-audit --help
```

### `diagnose`

Run self-diagnostics to verify all features are working

Aliases: `diag`, `doctor`

```bash
pmat diagnose --help
```

### `embed`

Manage semantic search embeddings for code search

Aliases: `emb`

```bash
pmat embed --help
```

### `enforce`

Enforce extreme quality standards using state machine

Aliases: `enf`

```bash
pmat enforce --help
```

### `explain`

Explain what a check, metric, or grade means

Aliases: `explain-check`, `what-is`

```bash
pmat explain --help
```

### `extract`

Extract function boundaries from a single file (tree-sitter, no index)

Aliases: `ext`

```bash
pmat extract --help
```

### `falsify`

Falsify claims in a work item, spec, or ticket against the codebase

Aliases: `falsify-spec`

```bash
pmat falsify --help
```

### `five-whys`

Five Whys root cause analysis (Toyota Way methodology) This is the ONLY acceptable debugging method per CLAUDE.md policy

Aliases: `why`, `debug-whys`

```bash
pmat five-whys --help
```

### `hooks`

Pre-commit hook management and installation

Aliases: `hook`, `h`

```bash
pmat hooks --help
```

### `infra-score`

Infrastructure Score (0-100 + 12 bonus) for CI/CD quality

Aliases: `infra`, `ci-score`

```bash
pmat infra-score --help
```

### `init`

Bootstrap an agent-ready workspace: quality hook, MCP registration, skill and root rules file

Aliases: `bootstrap`

```bash
pmat init --help
```

### `kaizen`

Autonomous continuous improvement (Toyota Way Kaizen) Scans, fixes, commits, and files GitHub issues for remaining findings

Aliases: `improve`

```bash
pmat kaizen --help
```

### `localize`

Fault localization using Spectrum-Based Fault Localization (SBFL) Identify suspicious code locations based on test coverage data

Aliases: `fault`, `fl`

```bash
pmat localize --help
```

### `maintain`

Project maintenance commands (cleanup, validation, reports)

Aliases: `maint`, `m`

```bash
pmat maintain --help
```

### `mcp`

Connect pmat to an MCP client: every transport, in one place

```bash
pmat mcp --help
```

### `memory`

Memory management and optimization

```bash
pmat memory --help
```

### `oracle`

PMAT Oracle - PDCA loop for automated quality improvement (Toyota Way) Converges ANY Rust project toward perfect quality using CITL signals

Aliases: `fix`, `pdca`

```bash
pmat oracle --help
```

### `org`

[NOT AVAILABLE in the default build] Organizational intelligence — needs --features org-intelligence

Aliases: `organization`

```bash
pmat org --help
```

### `parity`

Parity: record the original, replay, gate (GH-1947)

```bash
pmat parity --help
```

### `perfection-score`

Unified 200-point Perfection Score (master-plan-pmat-work-system.md) Aggregates TDG, Repo Score, Rust Score, Coverage, Mutation, Docs, Performance

Aliases: `perfection`, `perfect`, `ps`

```bash
pmat perfection-score --help
```

### `popper-score`

Calculate Popper Falsifiability Score (0-100 scale)

Aliases: `popper`, `falsifiability`

```bash
pmat popper-score --help
```

### `predict-quality`

Predict when quality metrics will exceed thresholds (Phase 4 O(1) Quality Gates)

Aliases: `predict`

```bash
pmat predict-quality --help
```

### `project-diag`

Rust project diagnostics (20 checks across 5 categories)

Aliases: `pdiag`, `proj-diag`

```bash
pmat project-diag --help
```

### `prompt`

AI prompt generation (defect-aware, ticket-based, spec-based)

Aliases: `p`

```bash
pmat prompt --help
```

### `qa-work`

QA validation after work completion with Toyota Way quality gates

Aliases: `qa`, `quality`

```bash
pmat qa-work --help
```

### `qdd`

Quality-Driven Development (QDD) tool for creating and refactoring code with guaranteed quality

Aliases: `qd`

```bash
pmat qdd --help
```

### `quality-gates`

Run configurable quality gates on the current project

Aliases: `gates`, `qg`

```bash
pmat quality-gates --help
```

### `index`

Build the function index, or publish it as the repository's shared base.

```bash
pmat index [--project-path <DIR>] [--publish-shared] [--max-files <COUNT>]
```

Without a flag, rebuilds the local `.pmat/` index. With `--publish-shared`, writes
the index to `<git-common-dir>/pmat` (temp, fsync, rename). Every worktree of the
repository reads that base in place when it has no local index; queries never
write to it. Run it from a timer to refresh the base.

### `query`

Semantic code search with quality annotations (RAG-powered)

Aliases: `q`, `search-code`

```bash
pmat query --help
```

### `record-metric`

Record a quality metric observation (Phase 3.4 O(1) Quality Gates - CI/CD)

Aliases: `record`

```bash
pmat record-metric --help
```

### `red-team`

Red Team Mode: Automated hallucination detection for commits and code

Aliases: `rt`, `hallucination-detect`

```bash
pmat red-team --help
```

### `report`

Generate enhanced analysis reports

Aliases: `r`, `rep`

```bash
pmat report --help
```

### `repo-score`

Calculate repository health score (0-100 scale)

Aliases: `health`

```bash
pmat repo-score --help
```

### `review`

Machine review of a PR diff: exit 0 pass, 1 blocked, 2 not measured (#2176)

```bash
pmat review --help
```

### `roadmap`

Roadmap management with PDMT todos and quality gates

Aliases: `road`, `rm`

```bash
pmat roadmap --help
```

### `rust-project-score`

Calculate Rust project quality score (0-289 scale; the reported total excludes categories that do not apply to the project)

Aliases: `rust-score`

```bash
pmat rust-project-score --help
```

### `score`

Unified quality score — geometric composite (0-100)

```bash
pmat score --help
```

### `semantic`

Semantic code search using embeddings

Aliases: `sem`, `find-code`

```bash
pmat semantic --help
```

### `serve`

Serve the MCP tool surface over streamable HTTP (`--transport http`)

Aliases: `server`, `api`

```bash
pmat serve --help
```

### `show-metrics`

Show quality metrics and trends (Phase 3 O(1) Quality Gates)

Aliases: `metrics`, `trends`

```bash
pmat show-metrics --help
```

### `spec`

Specification management and validation

Aliases: `specification`

```bash
pmat spec --help
```

##### `spec review`

Validate a spec review artifact and stage it (goal-mode.md §6.3, CB-2111). It judges the review against the spec it names exactly as `pmat comply check --checks CB-2111` will (the spec's sha256 now, a plan sha256 of 64 hex digits, exactly one PASS lane per required role and no other lane, `agreed: true`, `partial: false`). It refuses an artifact path git ignores, or a symlink on the way to it. Then it writes the review to `docs/audits/spec-<slug>-review.json` and runs `git add` on it. A refusal writes nothing and exits non-zero, except a failed `git add`, which says the file is written and not staged. It never produces a review: that is a quorum's job, or a human's.

```bash
pmat spec review --record review.json
```

### `split`

Analyze and suggest semantic file splits using Louvain community detection

Aliases: `sp`

```bash
pmat split --help
```

### `sql`

Direct SQL access to the function index database

```bash
pmat sql --help
```

### `stack`

Cross-repo dependency coordination for the sovereign AI stack

Aliases: `stk`

```bash
pmat stack --help
```

### `tdg`

Grade technical debt and code quality (TDG - Technical Debt Grading)

Aliases: `grade`, `debt-grade`

```bash
pmat tdg --help
```

### `telemetry`

Telemetry and system monitoring

```bash
pmat telemetry --help
```

### `showcase`

Generate a self-contained repository quality showcase, 3D WebGPU/WebGL2 graph explorer, and MP4 walkthrough

```bash
pmat showcase --help
```

### `test`

Performance testing per SPECIFICATION.md Section 30

```bash
pmat test --help
```

### `test-discovery`

Systematic test discovery and fixing

Aliases: `test-fix`, `fix-tests`

```bash
pmat test-discovery --help
```

### `test-stability`

Detect flaky and timeout-sensitive tests

Aliases: `test-flaky`, `flaky`

```bash
pmat test-stability --help
```

### `validate-docs`

Validate documentation links

Aliases: `docs`, `doc`

```bash
pmat validate-docs --help
```

### `validate-readme`

Validate README/documentation for factual accuracy and hallucinations

Aliases: `readme`, `hallucination`

```bash
pmat validate-readme --help
```

### `verify`

Pre-flight verification for autonomous agents: run the CI-faithful gate set (format, complexity, satd, clippy, tests) fail-fast before committing

Aliases: `preflight`, `vfy`

```bash
pmat verify --help
```

### `work`

Unified GitHub/YAML workflow management

Aliases: `w`

```bash
pmat work --help
```
