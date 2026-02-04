# AI-VCS Getting Started Guide (for AI Agents)

**Purpose:** Walk an AI agent through every common version control scenario, comparing AI-VCS to git, and highlighting where the paradigm differs. Covers both the local MVP (SQLite) and the collaborative tier (PostgreSQL + pgvector).

---

## Core Principles (How to Think About AI-VCS)

### 1. Entities, Not Files

In git, the atom is a **file**. You create files, edit files, diff files, commit files.

In AI-VCS, the atom is a **semantic entity** — a function, class, type, test, or module. Files are just a rendering format for external tools (compilers, test runners, linters). You never edit a file directly. You edit entities in a graph, and files are derived when needed.

**Mental model shift:** Instead of "I'm going to edit `src/auth/login.ts`," think "I'm going to update the `auth.login` entity."

### 2. Graph Is the Only Write Authority

All writes go through the graph. Files are read-only derived views. If someone edits a file on disk, the graph doesn't know about it until explicitly told (`aivcs ingest`). This is the opposite of git, where the filesystem IS the working copy.

### 3. Every Change Has a Paper Trail

Git lets you commit with `git commit -m "stuff"` and no further ceremony. AI-VCS has two levels:

- **Exploration chains** (lightweight): Every `aivcs_patch` and `aivcs_entity` mutation is automatically tracked in an exploration chain. No ADR or tests required. This is your working copy — you can see what's dirty, diff against last commit, and roll back.

- **Transaction chains** (full ceremony): When you're ready to commit, you promote the exploration chain (or create a fresh transaction chain) with an ADR, acceptance criteria, tests, and test_proves. The system validates end-to-end.

This two-tier approach gives agents the freedom to iterate quickly while ensuring committed changes are well-documented and tested.

### 4. Render Rarely, Materialize Lazily

Files don't exist on disk most of the time. The graph holds everything. Files are only written to disk ("materialized") when an external tool needs them:
- Running tests
- Building/compiling
- Committing (needs tests to run)
- Explicit request (`aivcs render --materialize`)

Between those moments, everything lives in the graph + snapshots.

### 5. Relationships Are First-Class

Git knows nothing about relationships between code elements. AI-VCS tracks 16 relationship types: who calls whom, what types a function consumes and produces, what tests cover what entities, containment hierarchies, and more. This enables impact analysis that git can't do.

### 6. Two Tiers: Local and Collaborative

- **Local tier (SQLite):** Single agent, single machine. No branching, no remote. Chains handle concurrency within the single graph.
- **Collaborative tier (PostgreSQL + pgvector):** Multi-agent, networked. Branching, semantic merge, merge requests, real-time coordination. The database is the remote — no push/pull needed.

---

## Scenario Walkthroughs

### Scenario 1: Initialize a New Project

**Git:**
```bash
git init
```

**AI-VCS:**
```bash
aivcs init --name my-project
# Creates .aivcs/ directory with:
#   config.toml — project configuration (languages, test commands, source roots)
#   aivcs.db — SQLite database (or PostgreSQL connection)
# Runs migrations, seeds primitive types (string, number, bool, etc.)
```

**Difference:** AI-VCS has more up-front configuration because it needs to know how to parse and test your code. Git doesn't care about language.

---

### Scenario 2: Import an Existing Codebase

**Git:**
```bash
git add .
git commit -m "Initial import"
```

**AI-VCS:**
```bash
# Recursive import — processes all files matching configured extensions
aivcs ingest --recursive src/

# Or single file:
aivcs ingest src/auth/login.ts
```

Each file is parsed with tree-sitter. The system extracts entities, types, relationships, file preambles, and orphan comments. A propagation chain is created for the import with auto-generated ADRs. After import, you can query "what types does `auth.login` consume?" — git can't answer that.

**Recursive behavior:** Walks the directory, processes files in dependency-aware order (files with no imports first), creates a single propagation chain for the entire import, and reports per-file errors without aborting.

---

### Scenario 3: Create New Code (Add a Feature)

**Git:**
```bash
vim src/auth/login.ts
git add src/auth/login.ts
git commit -m "Add login function"
```

**AI-VCS (lightweight scaffolding):**
```
# Create entity stub — tracked in an exploration chain, no ADR needed
aivcs_entity({
  action: "create",
  name: "auth.login",
  kind: "function",
  source: "export function login(user: string, pass: string): string { ... }"
})
# → Entity created in DEFINED state
# → Exploration chain auto-created: "patch: auth.login"
# → Types and relationships extracted from source
```

**AI-VCS (full commit):**
```
# Option A: Fresh commit with full ceremony
aivcs_commit({
  entityName: "auth.login",
  kind: "function",
  type: "feature",
  context: "Users need to authenticate",
  acceptance_criteria: [
    "login accepts username and password parameters",
    "login returns a session token on success",
    "login throws AuthError on invalid credentials"
  ],
  testSource: "... vitest test code ...",
  testProves: [
    "login accepts username and",
    "login returns a session token",
    "login throws AuthError on invalid"
  ],
  implementationSource: "export function login(user: string, pass: string): string { ... }"
})

# Option B: Promote the exploration chain from scaffolding
aivcs_commit({
  chain_id: "tx_exploration_abc",    # Promote this exploration chain
  entityName: "auth.login",
  acceptance_criteria: [...],
  testSource: "...",
  testProves: [...]
  # No implementationSource needed — uses source already in graph from aivcs_entity
})
```

**Difference:** Two paths depending on certainty. Exploration for sketching, full commit for production. Both are tracked.

---

### Scenario 4: Edit Existing Code

**Git:**
```bash
vim src/auth/login.ts
git add src/auth/login.ts
git commit -m "Fix login error handling"
```

**AI-VCS (iterative patching):**
```
# Patch 1 — tracked in exploration chain automatically
aivcs_patch({
  entity: "auth.login",
  source: "export function login(user: string, pass: string): string { /* attempt 1 */ }"
})
# → Exploration chain created (or appended to existing one for this entity)
# → Pre-patch state saved for rollback
# → File snapshot invalidated

# Patch 2 — same chain, refining
aivcs_patch({
  entity: "auth.login",
  source: "export function login(user: string, pass: string): string { /* attempt 2 */ }"
})

# Happy with it? Commit:
aivcs_commit({
  chain_id: "tx_exploration_abc",
  entityName: "auth.login",
  type: "bugfix",
  root_cause: "Login didn't handle empty password",
  acceptance_criteria: ["login throws AuthError when password is empty"],
  testSource: "...",
  testProves: ["login throws AuthError when password"]
})

# Not happy? Discard all patches:
aivcs_abandon({ chain_id: "tx_exploration_abc" })
# → Entity restored to pre-chain state
```

**Difference:** Every patch is tracked. You can see what's dirty, diff against the baseline, and either commit or roll back. Git's staging area equivalent is the exploration chain.

---

### Scenario 5: View Current Status

**Git:**
```bash
git status
# Shows: modified files, staged files, untracked files
```

**AI-VCS:**
```
aivcs_status()
# Returns:
#   version: 42
#   files: { total: 15, snapshot_only: 10, materialized: 3, drifted: 2,
#            driftedPaths: ["src/auth/login.ts", "src/models/user.ts"] }
#   chains: {
#     active: 2, blocked: 0, exploration: 1,
#     activeChains: [
#       { id: "tx_abc", name: "patch: auth.login", type: "exploration",
#         phase: "IMPLEMENT", entities: ["auth.login", "auth.validate"] },
#       { id: "tx_def", name: "add OAuth support", type: "transaction",
#         phase: "SPECIFY", entities: ["auth.oauth"] }
#     ]
#   }
#   entities: { total: 87, dirty: 2,
#     byState: { DEFINED: 5, SPECIFIED: 3, IMPLEMENTED: 75, FAILING: 2, DEPRECATED: 2 } }
```

**Difference:** Git status is file-centric ("what files changed?"). AI-VCS status shows:
- **Dirty entities** (in active exploration chains = uncommitted work)
- **File pipeline health** (drifted files that need resolution)
- **Chain activity** (what's in progress, what's blocked)
- **Entity health** (any failing or defined-but-not-implemented?)

---

### Scenario 6: View Diff (What Specifically Changed?)

**Git:**
```bash
git diff                    # Unstaged changes
git diff --staged           # Staged changes
git diff HEAD~1             # Compared to last commit
git diff branch1..branch2   # Between branches
```

**AI-VCS (retrospective — what already changed):**
```
aivcs_history({
  entity: "auth.login",
  include: ["diff"]
})
# Returns:
#   diff: {
#     hasUncommitted: true,
#     chain: { id: "tx_abc", name: "patch: auth.login" },
#     source: {
#       before: "export function login(user: string, pass: string): string { /* old */ }",
#       after:  "export function login(user: string, pass: string, mfa?: string): string { /* new */ }"
#     }
#   }
```

**AI-VCS (forward-looking — what would break?):**
```
aivcs_whatIf({
  entity: "auth.login",
  proposedSource: "..."
})
# Returns: contract changes, affected entities, breaking changes, risk score
```

**Difference:** Git diff is line-by-line text comparison. AI-VCS has two diff modes:
- `aivcs_history` with `include: ["diff"]` — compares current state against last committed snapshot (like `git diff`)
- `aivcs_whatIf` — semantic forward-looking analysis (no git equivalent)

---

### Scenario 7: View History / Log

**Git:**
```bash
git log                          # Project history
git log -- src/auth/login.ts     # File history
git blame src/auth/login.ts      # Line-by-line attribution
```

**AI-VCS (entity history):**
```
aivcs_history({
  entity: "auth.login",
  include: ["all"]
})
# Returns:
#   previousNames: ["auth.authenticate"]
#   adrs: [{ id, type, acceptance_criteria, context }]
#   chains: [{ id, name, type, phase, started_at, committed_at }]
#   timeline: [
#     { type: "created", timestamp: ..., description: "..." },
#     { type: "patch", timestamp: ..., description: "...", chain_id: "tx_abc" },
#     { type: "chain_commit", timestamp: ..., description: "..." },
#     { type: "rename", timestamp: ..., description: "auth.authenticate → auth.login" }
#   ]
```

**AI-VCS (project-wide log):**
```
aivcs_history({ limit: 20 })
# No entity parameter → project-wide log
# Returns:
#   log: [
#     { chain: { id, name: "add OAuth support", committed_at: ... },
#       entities: ["auth.oauth", "auth.oauthCallback"],
#       adr: { type: "feature", context: "OAuth 2.0 support" } },
#     { chain: { id, name: "fix empty password", committed_at: ... },
#       entities: ["auth.login"],
#       adr: { type: "bugfix", context: "Login didn't validate empty passwords" } }
#   ]
```

**Difference:** Git history records *what* changed (diffs). AI-VCS records *why* (ADRs) and *what* (entity snapshots) and *how it was validated* (test_proves). Every change traces back to a documented decision. Project-wide log is the equivalent of `git log`.

---

### Scenario 8: Branching (Work on Multiple Things in Parallel)

**Git:**
```bash
git checkout -b feature/oauth
# ... work on OAuth ...
git checkout main
git checkout -b feature/rate-limiting
# ... work on rate limiting ...
```

**AI-VCS (local tier — SQLite):**

No branching on SQLite. Multiple chains can be active simultaneously on non-overlapping entities. If two chains touch the same entity, one gets BLOCKED. For parallel alternatives of the same entity, use `version_ns` ("auth.login" v1 and v2 as separate entities).

**AI-VCS (collaborative tier — PostgreSQL):**
```
# Create a branch — copy-on-write, stores only overrides
aivcs_branch({ action: "create", name: "feature/oauth", from: "main" })

# Switch to it
aivcs_branch({ action: "switch", name: "feature/oauth" })

# Work on the branch — patches, entity creates, all scoped to this branch
aivcs_patch({ entity: "auth.login", source: "... add provider param ..." })
aivcs_entity({ action: "create", name: "auth.oauth", kind: "function", source: "..." })

# Commit on the branch
aivcs_commit({ entityName: "auth.oauth", ... })

# Switch back
aivcs_branch({ action: "switch", name: "main" })
# auth.login is unchanged on main — branch changes are isolated
```

**Difference:** Git branches fork files. AI-VCS branches fork entities. A branch with 3 entity changes out of 50,000 stores 3 rows, not 50,000. And merge is semantic — see Scenario 9.

---

### Scenario 9: Merging

**Git:**
```bash
git checkout main
git merge feature/oauth
# CONFLICT in src/auth/login.ts — line-by-line text conflict
# Manually resolve conflict markers: <<<< ==== >>>>
git add src/auth/login.ts
git commit
```

**AI-VCS (local tier — chain conflict resolution):**
```
# Chain is BLOCKED — another chain committed changes to the same entity
# 1. Inspect what changed
aivcs_history({ entity: "auth.login", include: ["diff"] })

# 2. Rebase chain (update base_version, BLOCKED → IMPLEMENT)
aivcs_commit({ chain_id: "tx_blocked", ... })

# 3. Re-patch with updated implementation
aivcs_patch({ entity: "auth.login", chain_id: "tx_blocked", source: "... updated ..." })

# 4. Re-commit
aivcs_commit({ chain_id: "tx_blocked", ... })
```

**AI-VCS (collaborative tier — semantic branch merge):**
```
aivcs_merge({ from: "feature/oauth", into: "main", strategy: "auto" })
# Returns:
#   merged: true
#   entities: {
#     clean: ["auth.oauth", "auth.oauthCallback"],     — no conflict
#     autoMerged: ["auth.login"],                        — different aspects, auto-resolved
#     conflicted: []                                      — would need manual resolution
#   }
#   autoMergeDetails: [{
#     entity: "auth.login",
#     reason: "Branch modified signature (added provider param),
#              main modified body (fixed error handling).
#              Changes are to different aspects — auto-merged.",
#     confidence: "high"
#   }]
```

**Difference:** This is where entity-first VCS shines. Git sees text lines and produces conflict markers. AI-VCS understands entity contracts — it knows that a signature change and a body change are independent aspects. It can auto-merge changes that git would flag as conflicts. When there IS a real conflict, it's described semantically ("both branches changed the return type") not textually ("line 7 conflicts").

---

### Scenario 10: Revert / Undo Changes

**Git:**
```bash
git revert HEAD              # New commit undoing the last one
git reset --hard HEAD~1      # Destroy last commit (dangerous)
git checkout -- file.ts      # Discard uncommitted changes
```

**AI-VCS (discard uncommitted patches):**
```
# Abandon the exploration chain — restores all entities to pre-chain state
aivcs_abandon({ chain_id: "tx_exploration_abc" })
# → All patched entities restored to their state before the chain started
# Equivalent to: git checkout -- .
```

**AI-VCS (revert a single entity's patches):**
```
aivcs_patch({ entity: "auth.login", revert: true })
# → Restores auth.login to its pre-chain state within the current exploration chain
# Equivalent to: git checkout -- src/auth/login.ts
```

**AI-VCS (revert a committed change):**
```
# Reverts go through the full commit pipeline with an ADR explaining why
aivcs_commit({
  entityName: "auth.login",
  type: "refactor",
  context: "Reverting OAuth changes — introduced regression in session handling",
  acceptance_criteria: ["auth.login restores pre-OAuth behavior"],
  implementationSource: "<source from historical entity_snapshot>",
  testSource: "...",
  testProves: ["auth.login restores pre-OAuth"]
})
```

**Difference:** Uncommitted revert is instant (abandon chain or per-entity revert). Committed revert is intentionally a full pipeline operation — the revert itself becomes a documented decision with an ADR explaining why.

---

### Scenario 11: Search the Codebase

**Git:**
```bash
git grep "login"                    # Text search
git log -S "login" --all            # Find commits that added/removed "login"
```

**AI-VCS:**
```
aivcs_search({
  query: "authentication login function",
  kind: "function",
  limit: 10
})
# Returns semantically similar entities, ranked by embedding similarity
# Finds "authenticate", "verifyCredentials", "signIn" — not just exact text matches
```

**Difference:** Git search is text-based. AI-VCS search is **semantic** — 384-dim embeddings via MiniLM, with pgvector HNSW indexing on the collaborative tier. On branches, search is branch-aware: modified entities use branch-specific embeddings.

---

### Scenario 12: Refactor / Rename

**Git:**
```bash
git mv src/auth/login.ts src/auth/authenticate.ts
git commit -m "Rename login to authenticate"
```

**AI-VCS:**
```
aivcs_entity({
  action: "rename",
  entity: "auth.login",
  name: "auth.authenticate"
})
# Side effects:
#   1. Old name recorded in entity_previous_names with timestamp
#   2. File snapshots for old AND new inferred paths invalidated
#   3. Tracked in exploration chain
#   4. Agent should run aivcs_whatIf to discover affected callers

# Then patch callers as needed:
aivcs_patch({ entity: "routes.authHandler", source: "... updated import ..." })
```

**Difference:** Git tracks renames heuristically (by content similarity). AI-VCS tracks them explicitly with full history. The relationship graph tells you exactly which callers need updating.

---

### Scenario 13: Delete Code

**Git:**
```bash
git rm src/auth/legacy.ts
git commit -m "Remove legacy auth"
```

**AI-VCS (deprecate — preferred):**
```
aivcs_entity({ action: "deprecate", entity: "auth.legacyLogin" })
# → State transitions to DEPRECATED
# → Entity snapshot created (preserves history)
# → Entity and all history preserved
# → Tracked in exploration chain
```

**AI-VCS (hard delete — cleanup only):**
```
aivcs_entity({ action: "delete", entity: "auth.legacyLogin", force: true })
# → Entity, relationships, ADRs, snapshots, embeddings all deleted
# → Use only for erroneously created entities
```

**Difference:** AI-VCS prefers deprecation over deletion. A deprecated entity stays in the graph with full history — you can always see what was there and why it was removed. Hard delete is the nuclear option for cleanup.

---

### Scenario 14: Add Tests

**Git:** Git doesn't know about tests. You write test files and commit them like any other code.

**AI-VCS:**
```
aivcs_commit({
  entityName: "auth.login",
  type: "test",
  acceptance_criteria: ["login is tested for empty password case"],
  testSource: "describe('login', () => { it('rejects empty password', ...) })",
  testProves: ["login is tested for empty password"]
})
```

**Difference:** Tests are semantically linked to entities via `tested_by` relationships and `test_proves` records. You can query "which tests cover `auth.login`?" and "which acceptance criteria are proven?" — git can't answer either.

---

### Scenario 15: Impact Analysis (No Git Equivalent)

**Git:** Doesn't exist. You grep, you guess, you miss things.

**AI-VCS:**
```
aivcs_whatIf({
  entity: "auth.login",
  proposedSource: "export function login(user: string, pass: string, mfa?: string): string { ... }",
  depth: 5
})
# Returns:
#   contractChanges: [{ type: "consumes_added", breaking: false, details: "New optional param: mfa" }]
#   affectedEntities: [
#     { name: "routes.authHandler", depth: 1, reason: "calls auth.login", autoFixable: true },
#     { name: "middleware.requireAuth", depth: 2, reason: "calls routes.authHandler" }
#   ]
#   metrics: { affectedCount: 2, breakingCount: 0, riskScore: 0.15, risk: "low" }
```

**Difference:** The killer feature. AI-VCS knows the full dependency graph, so it tells you exactly what breaks, at what depth, and whether it's auto-fixable. Git has no concept of this.

---

### Scenario 16: Work With External Tools (Tests, Build, Lint)

**Git:** Files are always on disk. External tools just work.

**AI-VCS:**
```
# Materialize files so the compiler can see them
aivcs render --materialize --all

# Run tests (auto-materializes needed files)
aivcs test auth.login

# Build (auto-materializes)
aivcs build
```

**Difference:** Since files don't normally exist on disk, you must materialize them. But `test`, `build`, and `commit` auto-materialize, so in practice you rarely do it manually.

**Usability note:** `ls src/` might show nothing. The code exists in the graph, not on disk.

---

### Scenario 17: Collaboration (Multiple Agents)

**Git:**
```bash
git push origin feature/oauth
git pull origin main
# Each person has a full local copy
```

**AI-VCS (local tier):** Single agent, single machine. No remote.

**AI-VCS (collaborative tier):**
```toml
# config.toml
[storage]
backend = "postgresql"
connection = "postgresql://aivcs:pass@host:5432/myproject"
```

The database IS the remote. Multiple agents connect simultaneously. No push/pull needed — everyone reads and writes the shared graph.

```
# Agent A (working on OAuth)
aivcs_branch({ action: "create", name: "feature/oauth" })
aivcs_patch({ entity: "auth.login", source: "..." })

# Agent B (working on rate limiting) — different branch, no interference
aivcs_branch({ action: "create", name: "feature/rate-limiting" })
aivcs_entity({ action: "create", name: "api.rateLimiter", ... })

# Real-time awareness via LISTEN/NOTIFY:
# When Agent A commits on main, Agent B gets notified if it affects their entities
```

**Difference:** Git distributes full copies and syncs via push/pull. AI-VCS shares a single graph — agents see each other's work in real time, entity-level advisory locks prevent concurrent patches to the same entity on the same branch, and LISTEN/NOTIFY provides event awareness.

---

### Scenario 18: Merge Requests (Code Review)

**Git:**
```bash
git push origin feature/oauth
# Open PR on GitHub — reviewer sees file diffs, comments on lines
```

**AI-VCS (collaborative tier):**
```
# Open a merge request
aivcs_mr({
  action: "create",
  source: "feature/oauth",
  target: "main",
  title: "Add OAuth support",
  description: "Adds OAuth 2.0 flow with Google and GitHub providers"
})
```

**What the MR contains** (auto-generated):
```
Entity Changeset:
  + auth.oauth          (function)  — "Handle OAuth 2.0 authorization flow"
  + auth.oauthCallback  (function)  — "Process OAuth provider callback"
  + auth.OAuthConfig    (type)      — "Configuration for OAuth providers"
  ~ auth.login          (function)  — added optional `provider` parameter

Per-Entity Detail (auth.login):
  Signature: login(user, pass) → login(user, pass, provider?)
  Return type: string → AuthResult (BREAKING)
  ADR: "Support OAuth providers alongside password auth"
  Test coverage: 3/3 acceptance criteria proven

Impact Analysis:
  Breaking changes: 1 (return type of auth.login)
  Affected callers: 4
  Auto-fixable: 3
  Requires manual fix: 1 (middleware.requireAuth)
  Risk score: 0.45 (medium)

Checks:
  ✅ AC Coverage        All 5 criteria proven
  ✅ Tests              All pass on source branch
  ⚠️ Impact             1 breaking change → 4 callers
  ⚠️ Type Safety        Return type change needs propagation
```

**Review:**
```
# Entity-scoped review
aivcs_mr({
  action: "review",
  mr_id: "mr_123",
  verdict: "request_changes",
  entity: "auth.login",
  comment: "Return type break needs a migration path — add AuthResult.fromString()"
})

# Author addresses feedback
aivcs_patch({ entity: "auth.login", source: "... add migration method ..." })
# MR auto-updates: new impact analysis, new checks

# Approve and merge
aivcs_mr({ action: "review", mr_id: "mr_123", verdict: "approve" })
aivcs_mr({ action: "merge", mr_id: "mr_123" })
```

**Difference:** A git PR is a text diff reviewed line by line. An AI-VCS MR is a semantic changeset with:
- **Per-entity ADRs** explaining why each change was made
- **Automatic impact analysis** showing what breaks and what's auto-fixable
- **Test coverage proof** linking tests to acceptance criteria
- **Entity-scoped reviews** instead of line-scoped comments
- **Semantic merge** that can auto-resolve compatible changes

A maintainer reviews an MR in 30 seconds instead of 30 minutes.

---

### Scenario 19: Tagging / Releases

**Git:**
```bash
git tag v1.0.0
git tag -a v1.0.0 -m "First stable release"
```

**AI-VCS (local tier):**
Lightweight tags via `storage_meta`: `('tag:v1.0.0', '42')` mapping tag names to version numbers.

**AI-VCS (collaborative tier):**
Tags are `(name, version, branch_id)` tuples — immutable pointers to a point-in-time graph state.
```
# Tag the current state
aivcs_tag({ name: "v1.0.0", annotation: "First stable release" })

# Materialize the project as it was at v1.0.0
aivcs render --all --tag v1.0.0 --materialize

# Diff between tags — semantic, not textual
aivcs_diff({ from: "tag:v0.9.0", to: "tag:v1.0.0" })
# Returns: entities added/modified/deprecated between versions,
#          with contract changes and relationship deltas
```

---

### Scenario 20: Stash (Save Work in Progress)

**Git:**
```bash
git stash           # Save uncommitted changes
git stash pop       # Restore them
```

**AI-VCS:**

Exploration chains are the stash equivalent. Since every patch is tracked in a chain, you can:
```
# Check status — see your active exploration chains
aivcs_status()
# → exploration: 1, activeChains: [{ name: "patch: auth.login", ... }]

# Switch to something else — the exploration chain persists
# (On collaborative tier: switch branches)
aivcs_branch({ action: "switch", name: "hotfix/urgent" })

# Come back later — the exploration chain is still there
aivcs_branch({ action: "switch", name: "feature/oauth" })
aivcs_status()
# → Your exploration chain with all patches is still active
```

No explicit stash/pop needed. Exploration chains persist until committed or abandoned.

---

### Scenario 21: Contributing to a Large OSS Project (No Git Equivalent)

This is the scenario that makes entity-first VCS transformative. Consider a project with 50,000 entities.

**Git approach:**
```bash
git clone https://github.com/big-project/repo.git    # Download everything
# Agent must read files to find relevant code
# Agent must understand the whole file to make changes
# Agent submits PR — maintainer reviews 500-line diff
```

**AI-VCS approach:**
```
# Connect to the shared project
[storage]
backend = "postgresql"
connection = "postgresql://aivcs:pass@oss-project.example.com:5432/big-project"

# Search for relevant entities — semantic, not file browsing
aivcs_search({ query: "rate limiting for API endpoints" })
# → Finds api.rateLimiter and 3 related entities. ~2K tokens of context.

# Understand the contract
aivcs_get({ name: "api.rateLimiter", include: ["all"] })
# → Source, ADR, relationships, tests. Agent sees exactly what it needs.

# Check impact before changing anything
aivcs_whatIf({ entity: "api.rateLimiter", proposedSource: "..." })
# → 5 affected callers, 0 breaking changes. Safe to proceed.

# Create branch, make changes
aivcs_branch({ action: "create", name: "fix/rate-limit-bypass" })
aivcs_patch({ entity: "api.rateLimiter", source: "..." })
aivcs_commit({ ... })

# Open MR — maintainer gets semantic review surface
aivcs_mr({
  action: "create",
  title: "Fix rate limit bypass on batch endpoints",
  description: "..."
})
# MR auto-generates: entity changeset, impact analysis, test coverage proof
# Maintainer sees: 1 entity modified, 0 breaking changes, 2/2 AC proven, risk: low
# Reviewed and merged in minutes, not hours.
```

**Why this matters:**
- The agent used ~10K tokens of context out of a 50,000-entity project
- It never needed to read files — only entities and their relationships
- Impact analysis proved the change was safe before the maintainer saw it
- The MR is a semantic summary, not a 500-line diff
- An agent with a 100K context window can meaningfully contribute to a million-line codebase

This is not possible with git. Git requires cloning the full repo, reading files to find code, guessing at dependencies, and submitting text diffs. The context requirements are 10-100x higher.

---

## Summary

### Tool Reference (11 MCP Tools)

| Tool | Purpose | Git Equivalent |
|------|---------|----------------|
| `aivcs_get` | Read entity with context | `cat file` + grep |
| `aivcs_search` | Semantic search | `git grep` (but semantic) |
| `aivcs_history` | Entity or project history, with diff | `git log`, `git diff` |
| `aivcs_whatIf` | Impact analysis | *(no equivalent)* |
| `aivcs_patch` | Edit entity source (tracked) | Edit file in working copy |
| `aivcs_commit` | Full commit pipeline or promote chain | `git commit` |
| `aivcs_entity` | CRUD: create, update, rename, deprecate, delete | `git add`, `git rm`, `git mv` |
| `aivcs_abandon` | Discard uncommitted work | `git checkout -- .` |
| `aivcs_render` | Generate files from graph | *(files always exist in git)* |
| `aivcs_ingest` | Import files into graph | `git add` (but with parsing) |
| `aivcs_status` | Project health + dirty entities | `git status` |

### Collaborative Tier Additional Tools

| Tool | Purpose | Git/GitHub Equivalent |
|------|---------|----------------------|
| `aivcs_branch` | Create, switch, list, delete branches | `git branch`, `git checkout` |
| `aivcs_merge` | Semantic three-way merge | `git merge` (but semantic) |
| `aivcs_mr` | Create, review, merge MRs | GitHub Pull Requests (but semantic) |

### Key Mental Model Shifts from Git

1. **Think entities, not files.** Files are derived views.
2. **The graph is the working copy.** `aivcs_patch` replaces editing files.
3. **Exploration chains are your staging area.** Every mutation is tracked, rollback is free.
4. **Commits are ceremonies.** ADR + tests + validation. Intentionally heavy.
5. **Impact analysis before you commit.** `whatIf` tells you what breaks.
6. **Merge is semantic, not textual.** The system understands contracts.
7. **MRs are self-documenting.** ADRs, impact analysis, and test coverage are built in.
8. **Context is minimal.** You only need the entities you're touching, not the whole project.
